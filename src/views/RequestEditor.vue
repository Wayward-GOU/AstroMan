<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import { message, Modal } from 'ant-design-vue'
import { flyDroplet } from '@/design/droplet'
import { open, save as saveFile } from '@tauri-apps/plugin-dialog'
import { convertFileSrc } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import {
  ThunderboltOutlined,
  SendOutlined,
  SaveOutlined,
  DeleteOutlined,
  CloseOutlined,
  CopyOutlined,
  CheckOutlined,
  EditOutlined,
  CodeOutlined,
  FileTextOutlined,
  PlusOutlined,
  SettingOutlined,
  SearchOutlined,
  HistoryOutlined,
  KeyOutlined,
  SafetyCertificateOutlined,
  FormatPainterOutlined,
  WarningOutlined,
  ExclamationCircleOutlined,
  AimOutlined,
  DownOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
  FolderOutlined,
  FolderOpenOutlined,
  ImportOutlined,
  MoreOutlined,
} from '@ant-design/icons-vue'
import AiSparkIcon from '@/components/AiSparkIcon.vue'
import KeyValueEditor from '@/components/KeyValueEditor.vue'
import CodeArea from '@/components/CodeArea.vue'
import ResponseBody from '@/components/ResponseBody.vue'
import ScriptOutputPanel from '@/components/ScriptOutputPanel.vue'
import EnvironmentDrawer from '@/components/EnvironmentDrawer.vue'
import DocsPreviewDrawer from '@/components/DocsPreviewDrawer.vue'
import RequestEntityEditor from '@/components/RequestEntityEditor.vue'
import RequestHistoryDrawer from '@/components/RequestHistoryDrawer.vue'
import PaneDivider from '@/components/split/PaneDivider.vue'
import ProjectToolbar from '@/components/ProjectToolbar.vue'
import { useAiAssistStore } from '@/stores/aiAssist'
import {
  requestAssertionPrompt,
  requestExplainPrompt,
  requestOptimizePrompt,
  requestPostScriptPrompt,
} from '@/utils/aiScenarios'
import { useProjectStore } from '@/stores/project'
import { MAX_REQUEST_TABS, useTabsStore } from '@/stores/tabs'
import { useErrorDialogStore } from '@/stores/errorDialog'
import { useWorkspaceStore, type RequestTurnState, type RequestWorkspaceSnapshot } from '@/stores/workspace'
import { setHandoff } from '@/stores/handoff'
import { formatDateTime } from '@/utils/datetime'
import { buildSnippets, previewRequest, type Snippet } from '@/utils/curl'
import { checkJsonTemplate, formatJsonTemplateLooseAsync } from '@/utils/formatJson'
import {
  describeLooseRepairs,
  extractJsonErrorLocation,
  parseLooseJson,
  type LooseRepair,
} from '@/utils/looseJson'
import { encodeFormPart, parseFormBody } from '@/utils/formBody'
import { formatXml, looksLikeXml } from '@/utils/xmlFormat'
import { findMatches } from '@/utils/jsonHighlight'
import { replaceAllLiteral } from '@/utils/bodyReplace'
import {
  REQUEST_BODY_MAX_BYTES,
  REQUEST_BODY_WARN_BYTES,
  bodyBytes,
  bodySizeLevel,
  isFileBackedBodyType,
  UPLOAD_FILE_MAX_BYTES,
} from '@/utils/bodySize'
import { diffLines, diffStats, type DiffLine } from '@/utils/diff'
import { forgetLastRequest, readLastRequest, rememberLastRequest } from '@/utils/lastRequest'
import {
  countEntityFields,
  mergeEntityEdits,
  parseEntityDoc,
  serializeEntityDoc,
} from '@/utils/entitySchema'
import * as api from '@/api'
import type {
  CollectionNode,
  CookieItem,
  Environment,
  FormField,
  GraphqlSchemaEntry,
  HttpRequestDetail,
  HttpResult,
  KeyValueItem,
  RequestAuth,
  RequestRun,
  RequestRunSummary,
  RequestSearchHit,
  RealtimeEvent,
  RealtimeStatus,
  SendRequestPayload,
} from '@/types/models'
import {
  clearRuntimeVars,
  listRuntimeVars,
  renderRuntimeVars,
  setRuntimeVars,
  type ScriptAssertion,
  type ScriptLog,
  type ScriptRequest,
} from '@/utils/scriptRunner'
import { runScriptJob } from '@/utils/scriptHost'
import { summarizeScriptOutput } from '@/utils/scriptOutput'
import { POST_SCRIPT_EXAMPLES, PRE_SCRIPT_EXAMPLES } from '@/utils/scriptExamples'
import { copyToClipboard } from '@/utils/clipboard'

defineOptions({ name: 'RequestEditor' })

const route = useRoute()
const router = useRouter()
const store = useProjectStore()
const tabStore = useTabsStore()
const errorDialog = useErrorDialogStore()
const workspace = useWorkspaceStore()

function resolveRouteProjectId(): number {
  if (route.name === 'project') return Number(route.params.id) || 0
  if (route.name === 'request') return Number(route.query.projectId || 0)
  return 0
}

function resolveRouteRequestId(): number {
  if (route.name === 'request') return Number(route.params.id) || 0
  return 0
}

// 项目页与请求编辑页已经合并成同一个工作区：/project/:id 与 /request/:id?projectId= 共用本组件。
// 组件被 keep-alive 缓存，离开到其它页面时保留上次的项目 / 接口，回来时现场不丢。
const projectId = ref(resolveRouteProjectId())
const requestId = ref(resolveRouteRequestId())

watch(
  () => [route.name, route.params.id, route.query.projectId] as const,
  () => {
    if (route.name === 'project') {
      projectId.value = Number(route.params.id) || 0
      requestId.value = 0
    } else if (route.name === 'request') {
      projectId.value = Number(route.query.projectId || 0) || projectId.value
      requestId.value = Number(route.params.id) || 0
    }
  },
)

function emptyAuth(): RequestAuth {
  return {
    kind: 'none',
    token: '',
    username: '',
    password: '',
    key: '',
    value: '',
    addTo: 'header',
    tokenUrl: '',
    clientId: '',
    clientSecret: '',
    scope: '',
  }
}

const form = ref<HttpRequestDetail>({
  collectionId: 0,
  name: '',
  method: 'GET',
  protocol: 'http',
  url: '',
  headers: [],
  params: [],
  bodyType: 'none',
  body: '',
  bodyMeta: '',
  preScript: '',
  postScript: '',
  assertions: '',
  auth: emptyAuth(),
})

const loading = ref(true)
const saving = ref(false)
/** 本组件里仍在后台执行的请求（按接口 id）：切走再切回仍显示“发送中” */
const sendingRequestIds = reactive(new Set<number>())
const result = ref<HttpResult | null>(null)
/** live = 本次实时响应；run = 从运行记录有损恢复 */
const resultSource = ref<'live' | 'run' | 'none'>('none')
const restoredRunId = ref<number | null>(null)
const sending = computed(() => {
  const id = form.value.id
  if (!id) return false
  return sendingRequestIds.has(id) || workspace.isInflight(id)
})
const responseBodyRef = ref<{
  openSearch: (initial?: string) => void
  scrollToTop: () => void
} | null>(null)
const tabsScrollEl = ref<HTMLElement | null>(null)
const activeTab = ref('params')
const responseTab = ref('body')
const insecure = ref(false)
const envId = ref<number | null>(null)
const envDrawerOpen = ref(false)
const docsOpen = ref(false)
const historyOpen = ref(false)

/* ---------- 发送选项：协议 / 重定向 / 重试（v1.0.8） ----------
   这几个是「发一次怎么发」的开关，不属于接口定义本身，所以存本地偏好而不是写库，
   避免为它们做一次表结构迁移。 */
const SEND_OPT_KEY = 'astroman.send.opts'

interface SendOpts {
  protocol: 'auto' | 'http1' | 'http2'
  followRedirects: boolean
  retryEnabled: boolean
  retryMaxAttempts: number
  retryAllowNonIdempotent: boolean
}

function loadSendOpts(): SendOpts {
  const fallback: SendOpts = {
    protocol: 'auto',
    followRedirects: true,
    retryEnabled: false,
    retryMaxAttempts: 3,
    retryAllowNonIdempotent: false,
  }
  try {
    const raw = localStorage.getItem(SEND_OPT_KEY)
    if (!raw) return fallback
    const parsed = JSON.parse(raw) as Partial<SendOpts>
    return {
      protocol: parsed.protocol === 'http1' || parsed.protocol === 'http2' ? parsed.protocol : 'auto',
      followRedirects: parsed.followRedirects !== false,
      retryEnabled: parsed.retryEnabled === true,
      retryMaxAttempts: Math.min(4, Math.max(1, Number(parsed.retryMaxAttempts) || 3)),
      retryAllowNonIdempotent: parsed.retryAllowNonIdempotent === true,
    }
  } catch {
    return fallback
  }
}

const initialOpts = loadSendOpts()
const protocol = ref<'auto' | 'http1' | 'http2'>(initialOpts.protocol)
const followRedirects = ref(initialOpts.followRedirects)
const retryEnabled = ref(initialOpts.retryEnabled)
const retryMaxAttempts = ref(initialOpts.retryMaxAttempts)
const retryAllowNonIdempotent = ref(initialOpts.retryAllowNonIdempotent)

watch([protocol, followRedirects, retryEnabled, retryMaxAttempts, retryAllowNonIdempotent], () => {
  try {
    localStorage.setItem(
      SEND_OPT_KEY,
      JSON.stringify({
        protocol: protocol.value,
        followRedirects: followRedirects.value,
        retryEnabled: retryEnabled.value,
        retryMaxAttempts: retryMaxAttempts.value,
        retryAllowNonIdempotent: retryAllowNonIdempotent.value,
      }),
    )
  } catch {
    /* 隐私模式下 localStorage 可能不可写，忽略 */
  }
})

/** 在途请求标识：后端按它定位要取消的那一条 */
const requestKey = ref('')
/** 本次是否被用户主动停止（用于把「取消」和「报错」区分开） */
const wasCancelled = ref(false)

const IDEMPOTENT_METHODS = new Set(['GET', 'HEAD', 'OPTIONS', 'PUT', 'DELETE', 'TRACE'])
const retryAvailable = computed(() => IDEMPOTENT_METHODS.has(form.value.method.toUpperCase()))
/** 非幂等方法想重试必须显式勾选，否则后端会拒绝重试 */
const retryNeedsConfirm = computed(() => retryEnabled.value && !retryAvailable.value)

/* ---------- 环境变量抽屉 ---------- */
/** 抽屉内新增 / 修改 / 删除环境后，同步项目环境列表，请求里用到的变量立即生效 */
function onEnvsChanged(list: Environment[]) {
  store.environments = list
  if (envId.value && !list.some((item) => item.id === envId.value)) {
    envId.value = list.find((item) => item.isActive)?.id ?? list[0]?.id ?? null
  }
}

/* ---------- 页面内 AI 分析 ---------- */
const aiAssist = useAiAssistStore()

/** AI 菜单分流：页面内分析抽屉 vs. 带着现场去航仔 */
function onAiMenu(kind: string) {
  if (kind === 'handoff') {
    goHangzaiWithContext()
    return
  }
  runAi(kind)
}

function runAi(kind: string) {
  const detail = form.value
  if (!detail.url?.trim()) {
    message.warning('先填写接口 URL 再做分析')
    return
  }
  const options: Record<string, { title: string; prompt: string }> = {
    explain: { title: '接口响应分析', prompt: requestExplainPrompt(detail, result.value) },
    assert: { title: '生成断言脚本', prompt: requestAssertionPrompt(detail, result.value) },
    post: { title: '生成后置脚本', prompt: requestPostScriptPrompt(detail, result.value) },
    optimize: { title: '接口定义优化', prompt: requestOptimizePrompt(detail) },
  }
  const picked = options[kind]
  if (!picked) return
  void aiAssist.show({
    ...picked,
    source: 'request',
    hint: `${detail.method} ${detail.url}${result.value ? ` · 最近响应 ${result.value.status}` : ' · 未发送过请求'}`,
  })
}

/**
 * 5.5 页面现场交接：把当前接口 / 响应一次性交给航仔。
 * 只做交接，不自动发送；航仔侧展示上下文条，由用户决定问什么。
 */
function goHangzaiWithContext() {
  const detail = form.value
  if (!detail.url?.trim()) {
    message.warning('先填写接口 URL 再去航仔')
    return
  }
  const note =
    result.value && resultSource.value === 'run'
      ? '\n\n【页面现场说明】上面的响应来自最近一次运行记录，不是本次刚发出的请求。'
      : ''
  setHandoff({
    source: 'request',
    title: `${detail.method.toUpperCase()} ${detail.url}${result.value ? ` · ${result.value.status}` : ' · 未发送'}`,
    prompt: requestExplainPrompt(detail, result.value) + note,
    projectId: projectId.value || undefined,
    requestId: detail.id ?? undefined,
  })
  router.push('/ai')
}

/* ---------- 自动保存 ---------- */
const autoState = ref<'saved' | 'dirty' | 'saving' | 'error'>('saved')
let hydrating = true
/** 表单变更版本号：自动保存期间继续编辑时，用版本号判断是否还需再存一次 */
let formVersion = 0
let savedVersion = 0
let saveTimer: number | undefined
let saveQueue: Promise<boolean> = Promise.resolve(true)

function syncTabMeta() {
  if (!form.value.id) return
  const name = form.value.name.trim() || '未命名请求'
  tabStore.touch(form.value.id, name, form.value.method)
  // 「打开其他接口」下拉是进页面时拉的一次快照，改名/改方法后同步一份，免得显示旧名字
  const hit = quickOptions.value.find((item) => item.id === form.value.id)
  if (hit) {
    hit.name = name
    hit.method = form.value.method
  }
}

/** Body 越大，保存往返（含 SQLite 写入）越慢，延长防抖避免输入期间反复排队 */
function autoSaveDelay() {
  const length = (form.value.body ?? '').length
  if (length > 2 * 1024 * 1024) return 3000
  if (length > 256 * 1024) return 2000
  if (length > 64 * 1024) return 1500
  return 900
}

function scheduleAutoSave() {
  if (saveTimer) window.clearTimeout(saveTimer)
  saveTimer = window.setTimeout(() => {
    saveTimer = undefined
    void save(false)
  }, autoSaveDelay())
}

watch(
  form,
  () => {
    if (hydrating || !form.value.id) return
    formVersion += 1
    autoState.value = 'dirty'
    syncTabMeta()
    scheduleAutoSave()
  },
  { deep: true },
)

/* ---------- W3：请求类型与实时调试（SSE / WebSocket） ----------
   请求类型写在接口定义里（requests.protocol），和「发一次用 HTTP/1.1 还是 h2」
   的发送选项是两回事，不要混用。 */
const REQUEST_PROTOCOLS = [
  { value: 'http', label: 'HTTP' },
  { value: 'graphql', label: 'GraphQL' },
  { value: 'sse', label: 'SSE' },
  { value: 'websocket', label: 'WS' },
]
const requestProtocol = computed(() => form.value.protocol || 'http')
const isRealtime = computed(
  () => requestProtocol.value === 'sse' || requestProtocol.value === 'websocket',
)
const isGraphqlProtocol = computed(() => requestProtocol.value === 'graphql')

const MAX_REALTIME_EVENTS = 5000
const rtSessionId = ref('')
const rtStatus = ref<RealtimeStatus | null>(null)
const rtEvents = ref<RealtimeEvent[]>([])
const rtInput = ref('')
const rtBusy = ref(false)
const rtAutoReconnect = ref(true)
const rtPingMs = ref(30000)
const rtListEl = ref<HTMLElement | null>(null)
const rtUnlisteners: UnlistenFn[] = []

const rtConnected = computed(
  () => !!rtSessionId.value && (rtStatus.value?.state === 'open' || rtStatus.value?.state === 'connecting'),
)
const rtStateText = computed(() => {
  const state = rtStatus.value?.state
  if (!rtSessionId.value && !rtStatus.value) return '未连接'
  return (
    { connecting: '连接中', open: '已连接', closed: '已断开', error: '连接失败' }[state ?? ''] ??
    state ??
    '未连接'
  )
})

function makeRealtimeSessionId() {
  return `rt-${Date.now()}-${Math.random().toString(16).slice(2, 8)}`
}

function scrollRealtimeToEnd() {
  void nextTick(() => {
    const el = rtListEl.value
    if (el) el.scrollTop = el.scrollHeight
  })
}

function onRealtimeEvent(event: RealtimeEvent) {
  if (!event || event.sessionId !== rtSessionId.value) return
  rtEvents.value.push(event)
  if (rtEvents.value.length > MAX_REALTIME_EVENTS) {
    rtEvents.value.splice(0, rtEvents.value.length - MAX_REALTIME_EVENTS)
  }
  if (rtStatus.value && ['connecting', 'open', 'closed', 'error'].includes(event.type)) {
    rtStatus.value = {
      ...rtStatus.value,
      state: event.type,
      error: event.error ?? rtStatus.value.error,
      closeReason: event.closeReason ?? rtStatus.value.closeReason,
    }
  }
  scrollRealtimeToEnd()
}

function onRealtimeStatus(status: RealtimeStatus) {
  if (!status || status.sessionId !== rtSessionId.value) return
  rtStatus.value = status
}

async function connectRealtime() {
  if (!isRealtime.value || rtBusy.value) return
  const url = renderRuntimeVars(form.value.url.trim())
  if (!url) {
    message.warning('请先填写连接地址')
    return
  }
  // 连接使用的是当前编辑内容，先落库再连，避免切走丢改动
  await flushSave()
  rtEvents.value = []
  rtStatus.value = null
  const sessionId = makeRealtimeSessionId()
  rtSessionId.value = sessionId
  rtBusy.value = true
  try {
    const status = await api.realtimeConnect({
      sessionId,
      protocol: requestProtocol.value as 'sse' | 'websocket',
      url,
      headers: form.value.headers
        .filter((item) => item.enabled && item.key.trim())
        .map((item) => ({ ...item, value: renderRuntimeVars(item.value) })),
      envId: envId.value,
      autoReconnect: rtAutoReconnect.value,
      pingIntervalMs: requestProtocol.value === 'websocket' ? rtPingMs.value : undefined,
    })
    if (rtSessionId.value === sessionId) rtStatus.value = status
  } catch (e) {
    if (rtSessionId.value === sessionId) {
      rtSessionId.value = ''
      message.error(String(e))
    }
  } finally {
    rtBusy.value = false
  }
}

async function closeRealtime(silent = false) {
  const sessionId = rtSessionId.value
  if (!sessionId) return
  rtSessionId.value = ''
  if (rtStatus.value) {
    rtStatus.value = { ...rtStatus.value, state: 'closed', closeReason: '用户断开' }
  }
  try {
    await api.realtimeClose(sessionId)
  } catch {
    /* 后端可能已自行关闭，忽略 */
  }
  if (!silent) message.info('已断开实时连接')
}

async function sendRealtime() {
  const sessionId = rtSessionId.value
  if (!sessionId || requestProtocol.value !== 'websocket') return
  const text = rtInput.value
  if (!text) return
  try {
    await api.realtimeSend({ sessionId, data: text, kind: 'text' })
    rtInput.value = ''
  } catch (e) {
    message.error(String(e))
  }
}

function clearRealtimeLog() {
  rtEvents.value = []
}

function realtimePreview(event: RealtimeEvent): string {
  if (event.type === 'message' || event.type === 'sent') {
    if (event.messageType === 'binary') {
      const bytes =
        event.data && typeof event.data === 'object'
          ? Number((event.data as { bytes?: number }).bytes ?? 0)
          : 0
      return `[二进制] ${fmtSize(bytes)}`
    }
    if (typeof event.data === 'string') return event.data
    if (event.data === undefined || event.data === null) return ''
    return JSON.stringify(event.data, null, 2)
  }
  if (event.type === 'reconnect') {
    return `第 ${event.attempt ?? 1} 次重连 · ${event.reason || '流已结束'}`
  }
  if (event.type === 'notice') return event.message || ''
  if (event.type === 'error') return event.error || event.closeReason || '连接异常'
  if (event.type === 'closed') return event.closeReason || '连接已关闭'
  return ''
}

watch(isRealtime, (next) => {
  if (!next) void closeRealtime(true)
})

watch(
  () => form.value.id,
  () => {
    // 切接口时先断开上一条实时连接，避免后台会话泄漏
    void closeRealtime(true)
  },
)

/* ---------- W3：GraphQL Schema 浏览器（G-10） ----------
   Schema 按 (项目, endpoint) 缓存；请求头只在 introspection 时使用，不落库。 */
const gqlQueryAreaRef = ref<{ insertText: (text: string) => void } | null>(null)
const gqlSchema = ref<GraphqlSchemaEntry | null>(null)
const gqlSchemaLoading = ref(false)
const gqlSchemaError = ref('')
const gqlSchemaOpen = ref(false)
const gqlSchemaFilter = ref('')

interface GqlFieldNode {
  name: string
  type: string
  description?: string | null
}
interface GqlTypeNode {
  name: string
  kind: string
  description?: string | null
  fields: GqlFieldNode[]
  values: string[]
}

function gqlTypeName(type: unknown): string {
  if (!type || typeof type !== 'object') return ''
  const node = type as { kind?: string; name?: string | null; ofType?: unknown }
  if (node.kind === 'NON_NULL') return `${gqlTypeName(node.ofType)}!`
  if (node.kind === 'LIST') return `[${gqlTypeName(node.ofType)}]`
  return node.name || ''
}

const gqlTypes = computed<GqlTypeNode[]>(() => {
  if (!gqlSchema.value) return []
  try {
    const parsed = JSON.parse(gqlSchema.value.schemaJson)
    const schema = parsed?.data?.__schema ?? parsed?.__schema
    if (!schema) return []
    const list = Array.isArray(schema.types) ? schema.types : []
    return list
      .filter((type: { name?: string }) => !String(type.name ?? '').startsWith('__'))
      .map(
        (type: {
          name?: string
          kind?: string
          description?: string | null
          fields?: { name: string; description?: string | null; type?: unknown }[]
          inputFields?: { name: string; description?: string | null; type?: unknown }[]
          enumValues?: { name: string }[]
        }): GqlTypeNode => ({
          name: type.name ?? '',
          kind: type.kind ?? '',
          description: type.description ?? null,
          fields: (type.fields ?? type.inputFields ?? []).map((field) => ({
            name: field.name,
            description: field.description ?? null,
            type: gqlTypeName(field.type),
          })),
          values: (type.enumValues ?? []).map((value) => value.name),
        }),
      )
      .filter((type: GqlTypeNode) => type.name)
  } catch {
    return []
  }
})

const filteredGqlTypes = computed(() => {
  const keyword = gqlSchemaFilter.value.trim().toLowerCase()
  const types = keyword
    ? gqlTypes.value.filter(
        (type) =>
          type.name.toLowerCase().includes(keyword) ||
          type.fields.some((field) => field.name.toLowerCase().includes(keyword)),
      )
    : gqlTypes.value
  return types.slice(0, 300)
})

async function fetchGraphqlSchema() {
  if (!projectId.value) {
    message.warning('当前接口未关联项目，无法缓存 Schema')
    return
  }
  const endpoint = renderRuntimeVars(form.value.url.trim())
  if (!endpoint) {
    message.warning('请先填写 GraphQL 地址')
    return
  }
  gqlSchemaLoading.value = true
  gqlSchemaError.value = ''
  try {
    gqlSchema.value = await api.graphqlIntrospect({
      projectId: projectId.value,
      endpoint,
      headers: form.value.headers
        .filter((item) => item.enabled && item.key.trim())
        .map((item) => ({ ...item, value: renderRuntimeVars(item.value) })),
      envId: envId.value,
    })
    gqlSchemaOpen.value = true
  } catch (e) {
    gqlSchemaError.value = String(e)
  } finally {
    gqlSchemaLoading.value = false
  }
}

async function loadCachedGraphqlSchema() {
  if (!projectId.value) return
  const endpoint = form.value.url.trim()
  if (!endpoint.startsWith('http')) {
    gqlSchema.value = null
    return
  }
  try {
    gqlSchema.value = await api.graphqlSchemaGet(projectId.value, endpoint)
  } catch {
    gqlSchema.value = null
  }
}

function insertGraphqlField(name: string) {
  gqlQueryAreaRef.value?.insertText(name)
}

/* ---------- 脚本执行结果 ---------- */
const scriptLogs = ref<ScriptLog[]>([])
const scriptAssertions = ref<ScriptAssertion[]>([])
const scriptError = ref('')
const scriptVars = ref<Record<string, string>>({})
const scriptMs = ref(0)

/* ---------- 脚本示例 ---------- */
const preExample = ref<number>()
const postExample = ref<number>()
const preExampleOptions = PRE_SCRIPT_EXAMPLES.map((item, index) => ({
  label: item.label,
  value: index,
}))
const postExampleOptions = POST_SCRIPT_EXAMPLES.map((item, index) => ({
  label: item.label,
  value: index,
}))

function insertExample(phase: 'pre' | 'post', index?: number) {
  if (typeof index !== 'number') return
  const example = (phase === 'pre' ? PRE_SCRIPT_EXAMPLES : POST_SCRIPT_EXAMPLES)[index]
  if (!example) return
  if (phase === 'pre') {
    const current = form.value.preScript?.trim()
    form.value.preScript = current ? `${current}\n\n${example.code}` : example.code
    preExample.value = undefined
  } else {
    const current = form.value.postScript?.trim()
    form.value.postScript = current ? `${current}\n\n${example.code}` : example.code
    postExample.value = undefined
  }
}

const passedAssertions = computed(() => scriptAssertions.value.filter((item) => item.passed).length)
const failedAssertions = computed(() => scriptAssertions.value.length - passedAssertions.value)
const scriptSummary = computed(() =>
  summarizeScriptOutput({
    logs: scriptLogs.value,
    assertions: scriptAssertions.value,
    error: scriptError.value,
    durationMs: scriptMs.value,
  }),
)
/** 有日志 / 断言 / 错误任一产物时，即使请求未发出也要展示脚本输出 */
const hasScriptOutput = computed(() => scriptSummary.value.hasOutput)

function resetScriptOutput() {
  scriptLogs.value = []
  scriptAssertions.value = []
  scriptError.value = ''
  scriptMs.value = 0
}

/**
 * 切换接口时清空上一条接口的响应与脚本产物。
 * 路由复用同一个 RequestEditor 实例，不清空就会把 A 的响应带到 B 的标签页上。
 */
function resetResponseState() {
  result.value = null
  resultSource.value = 'none'
  restoredRunId.value = null
  wasCancelled.value = false
  // 旧接口的在途请求不再属于当前面板，按钮状态按当前接口的 inflight 重新计算
  cancelling.value = false
  requestKey.value = ''
  resetScriptOutput()
  // 运行时变量是跨接口共享的（例如登录接口写入 token），切标签时保留
  responseTab.value = 'body'
  bodyView.value = 'pretty'
  htmlPreview.value = false
  bodyAbsPath.value = ''
  bodyPreviewError.value = ''
  diffOpen.value = false
  diffBaseRunId.value = null
  diffCustomText.value = ''
  diffUseCustom.value = false
  expandedRunId.value = null
  runDetails.clear()
  runDetailLoading.clear()
}

function resetScriptVars() {
  clearRuntimeVars()
  scriptVars.value = {}
  message.success('已清空运行时变量')
}

/* ---------- 页面现场：内存快照 ---------- */
const RUN_BODY_CAP = 256 * 1024

function captureSnapshot(): Partial<RequestWorkspaceSnapshot> {
  const source = result.value
    ? resultSource.value === 'run'
      ? 'run'
      : 'live'
    : 'none'
  return {
    result: result.value,
    turn: {
      logs: scriptLogs.value.slice(),
      assertions: scriptAssertions.value.slice(),
      error: scriptError.value,
      ms: scriptMs.value,
    },
    responseTab: responseTab.value,
    bodyView: bodyView.value,
    activeTab: activeTab.value,
    bodyAbsPath: bodyAbsPath.value,
    bodyPreviewError: bodyPreviewError.value,
    expandedRunId: expandedRunId.value,
    diffOpen: diffOpen.value,
    diffBaseRunId: diffBaseRunId.value,
    diffCustomText: diffCustomText.value,
    diffUseCustom: diffUseCustom.value,
    resultSource: source,
    restoredRunId: source === 'run' ? restoredRunId.value ?? undefined : undefined,
  }
}

function restoreSnapshot(snapshot: RequestWorkspaceSnapshot) {
  result.value = snapshot.result
  resultSource.value = snapshot.resultSource
  restoredRunId.value = snapshot.restoredRunId ?? null
  scriptLogs.value = snapshot.turn.logs.slice()
  scriptAssertions.value = snapshot.turn.assertions.slice()
  scriptError.value = snapshot.turn.error
  scriptMs.value = snapshot.turn.ms
  responseTab.value = snapshot.responseTab
  bodyView.value = snapshot.bodyView
  // 预览是临时态，不入现场快照：切回标签时统一从源码开始
  htmlPreview.value = false
  activeTab.value = snapshot.activeTab
  bodyAbsPath.value = snapshot.bodyAbsPath
  bodyPreviewError.value = snapshot.bodyPreviewError
  expandedRunId.value = snapshot.expandedRunId
  diffOpen.value = snapshot.diffOpen
  diffBaseRunId.value = snapshot.diffBaseRunId
  diffCustomText.value = snapshot.diffCustomText
  diffUseCustom.value = snapshot.diffUseCustom
  wasCancelled.value = snapshot.result?.cancelled === true
}

function saveSnapshot(requestId = form.value.id) {
  if (!requestId) return
  workspace.save(requestId, captureSnapshot())
}

function headerOf(headers: Record<string, string> | undefined, name: string): string {
  if (!headers) return ''
  const key = Object.keys(headers).find((item) => item.toLowerCase() === name)
  return key ? headers[key] : ''
}

/** 从运行记录做有损恢复：只还原状态、头信息和最多 256KB 正文 */
async function restoreRunAsResult(summary: RequestRunSummary) {
  const run = await ensureRunDetail(summary.id)
  const headers = run?.responseHeaders ?? {}
  const body = run?.responseBody ?? summary.responseBodyPreview ?? ''
  const contentType = headerOf(headers, 'content-type')
  const binary = /^(image|audio|video|application\/octet-stream|application\/pdf)/i.test(
    contentType,
  )
  result.value = {
    status: run?.responseStatus ?? summary.responseStatus,
    statusText: run?.responseStatusText ?? summary.responseStatusText,
    durationMs: run?.durationMs ?? summary.durationMs,
    sizeBytes: run?.sizeBytes ?? summary.sizeBytes,
    headers,
    body: binary ? '' : body,
    truncated: summary.responseBodyTruncated || body.length >= RUN_BODY_CAP,
    error: run?.error ?? summary.error ?? null,
    bodyKind: binary ? 'binary' : 'text',
    bodyFile: null,
    bodyBytes: run?.sizeBytes ?? summary.sizeBytes,
    rawBytes: run?.sizeBytes ?? summary.sizeBytes,
    previewBase64: null,
    timings: null,
    httpVersion: '',
    redirects: [],
    retries: [],
    ignoredHeaders: [],
    cancelled: false,
  }
  resultSource.value = 'run'
  restoredRunId.value = summary.id
  wasCancelled.value = false
}

/** 只有“本次会话最后打开的接口”才做启动后有损恢复，避免打开旧接口时冒出陈年响应 */
function shouldRestoreFromRun(id: number): boolean {
  const last = readLastRequest(projectId.value)
  if (last?.id !== id) return false
  const newest = runs.value[0]
  if (!newest) return false
  return Date.now() - newest.createdAt < 7 * 24 * 3600_000
}

function activeEnvVars(): Record<string, string> {
  const env = store.environments.find((item) => item.id === envId.value)
  const map: Record<string, string> = {}
  for (const item of env?.variables ?? []) {
    if (item.key) map[item.key] = item.value
  }
  return map
}

function kvToMap(items: KeyValueItem[]): Record<string, string> {
  const map: Record<string, string> = {}
  for (const item of items) {
    const key = item.key.trim()
    if (!item.enabled || !key) continue
    map[key] = item.value
  }
  return map
}

function mapToItems(map: Record<string, string>): KeyValueItem[] {
  return Object.entries(map).map(([key, value]) => ({ key, value, enabled: true }))
}

const methods = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS']
const bodyTypes = [
  { label: 'JSON', value: 'json' },
  { label: 'Raw', value: 'raw' },
  { label: 'Form', value: 'form' },
  { label: 'Form-Data', value: 'multipart' },
  { label: 'Binary', value: 'binary' },
  { label: 'GraphQL', value: 'graphql' },
  { label: '无', value: 'none' },
]

const enabledParams = computed(() => form.value.params.filter((p) => p.enabled && p.key).length)
const enabledHeaders = computed(() => form.value.headers.filter((h) => h.enabled && h.key).length)

/** 发送时会被后端 faker 规则替换的表达式数量（URL / Header / Body 全算） */
/* faker 提示只在暂停输入后统计；原实现每次按键都 JSON.stringify 整个 form，
   Body 一大就会卡住输入 */
const FAKER_RE = /\{\{\s*faker:/gi
const fakerCount = ref(0)
let fakerCountTimer: number | undefined

function refreshFakerCount() {
  let count = 0
  const scan = (text?: string | null) => {
    if (text) count += (text.match(FAKER_RE) ?? []).length
  }
  const current = form.value
  scan(current.url)
  scan(current.body)
  for (const item of current.params) {
    scan(item.key)
    scan(item.value)
  }
  for (const item of current.headers) {
    scan(item.key)
    scan(item.value)
  }
  if (current.auth) {
    const auth = current.auth
    scan(auth.token)
    scan(auth.username)
    scan(auth.password)
    scan(auth.key)
    scan(auth.value)
    scan(auth.tokenUrl)
    scan(auth.clientId)
    scan(auth.clientSecret)
    scan(auth.scope)
  }
  fakerCount.value = count
}

function scheduleFakerCount() {
  if (fakerCountTimer) window.clearTimeout(fakerCountTimer)
  fakerCountTimer = window.setTimeout(() => {
    fakerCountTimer = undefined
    refreshFakerCount()
  }, 150)
}

watch(
  () => [form.value.url, form.value.body, form.value.params, form.value.headers, form.value.auth],
  scheduleFakerCount,
  { deep: true, immediate: true },
)
const FAKER_SAMPLES = [
  { label: '姓名', expr: '{{faker:name}}' },
  { label: '邮箱', expr: '{{faker:email}}' },
  { label: '手机号', expr: '{{faker:phone}}' },
  { label: 'UUID', expr: '{{faker:uuid}}' },
  { label: '日期', expr: '{{faker:date}}' },
  { label: '整数', expr: '{{faker:int(1,100)}}' },
  { label: '布尔', expr: '{{faker:bool}}' },
  { label: '城市', expr: '{{faker:city}}' },
  { label: '公司', expr: '{{faker:company}}' },
  { label: '单词', expr: '{{faker:word}}' },
]

async function copyFaker(expr: string) {
  try {
    await copyToClipboard(expr)
    message.success(`已复制 ${expr}`)
  } catch {
    message.error('复制失败')
  }
}

/* ---------- 认证 ---------- */
const authKinds = [
  { label: '无认证', value: 'none' },
  { label: 'Bearer Token', value: 'bearer' },
  { label: 'Basic Auth', value: 'basic' },
  { label: 'API Key', value: 'apikey' },
  { label: 'OAuth2', value: 'oauth2' },
]

const authKind = computed({
  get: () => form.value.auth?.kind ?? 'none',
  set: (value: RequestAuth['kind']) => {
    if (!form.value.auth) form.value.auth = emptyAuth()
    form.value.auth.kind = value
  },
})

const authActive = computed(() => authKind.value !== 'none')

const oauthLoading = ref(false)

async function fetchOauthToken() {
  const auth = form.value.auth
  if (!auth) return
  if (!auth.tokenUrl?.trim()) {
    message.warning('请填写 Token URL')
    return
  }
  oauthLoading.value = true
  try {
    const token = await api.oauth2Token(
      {
        tokenUrl: renderRuntimeVars(auth.tokenUrl.trim()),
        clientId: renderRuntimeVars(auth.clientId ?? ''),
        clientSecret: renderRuntimeVars(auth.clientSecret ?? ''),
        scope: renderRuntimeVars(auth.scope ?? ''),
      },
      insecure.value,
    )
    auth.token = token
    message.success('已获取访问令牌，发送请求时将自动使用')
  } catch (e) {
    message.error(String(e))
  } finally {
    oauthLoading.value = false
  }
}

/* ---------- Body 各类型草稿：切换类型时保留各自内容 ---------- */
const bodyDrafts = ref<Record<string, string>>({})

function parseBodyDrafts(raw?: string): Record<string, string> {
  if (!raw) return {}
  try {
    const parsed = JSON.parse(raw)
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      return Object.fromEntries(
        Object.entries(parsed).filter(([, value]) => typeof value === 'string'),
      ) as Record<string, string>
    }
  } catch {
    // 旧数据可能是空字符串或非法 JSON，按没有草稿处理
  }
  return {}
}

function rememberBodyDraft(type: string, body: string) {
  if (!type || type === 'none' || hydrating) return
  if (bodyDrafts.value[type] === body) return
  bodyDrafts.value = { ...bodyDrafts.value, [type]: body }
}

/**
 * 保存时序列化「其它类型」的草稿。
 * 当前类型的正文走 body 字段，不必重复存一份；这样大 Body 只在保存时序列化一次小对象，
 * 而不是每次按键都 JSON.stringify 整份草稿。
 */
function bodyMetaFor(type: string): string {
  const drafts: Record<string, string> = {}
  for (const [key, value] of Object.entries(bodyDrafts.value)) {
    if (key !== type) drafts[key] = value
  }
  return Object.keys(drafts).length ? JSON.stringify(drafts) : ''
}

/* ---------- multipart / binary / GraphQL ---------- */
/** multipart 的字段列表存在 Body 里（JSON 数组）；手改成单引号 / 尾逗号也要能读回来 */
function readMultipartFields(body: string): FormField[] {
  const text = (body ?? '').trim()
  if (!text) return []
  try {
    const parsed = JSON.parse(text)
    return Array.isArray(parsed) ? (parsed as FormField[]) : []
  } catch {
    try {
      const loose = parseLooseJson(text)
      return Array.isArray(loose.value) ? (loose.value as FormField[]) : []
    } catch {
      return []
    }
  }
}

const multipartFields = computed<FormField[]>({
  get() {
    if (form.value.bodyType !== 'multipart') return []
    return readMultipartFields(form.value.body)
  },
  set(fields) {
    form.value.body = JSON.stringify(fields)
  },
})

function addMultipartField(kind: 'text' | 'file') {
  multipartFields.value = [
    ...multipartFields.value,
    { key: '', value: '', enabled: true, kind },
  ]
}

function removeMultipartField(index: number) {
  const fields = [...multipartFields.value]
  fields.splice(index, 1)
  multipartFields.value = fields
}

async function pickFileForField(index: number) {
  const picked = await open({ multiple: false, directory: false })
  if (typeof picked !== 'string') return
  const fields = [...multipartFields.value]
  const field = fields[index]
  if (!field) return
  fields[index] = { ...field, value: picked, kind: 'file' }
  multipartFields.value = fields
}

const binaryPath = computed({
  get: () => (form.value.bodyType === 'binary' ? form.value.body || '' : ''),
  set: (value: string) => {
    form.value.body = value
  },
})

async function pickBinaryFile() {
  const picked = await open({ multiple: false, directory: false })
  if (typeof picked === 'string') binaryPath.value = picked
}

/* ---------- urlencoded 表单（表格编辑，存储仍为 a=b&c=d） ---------- */
const formFields = computed<KeyValueItem[]>({
  get() {
    if (form.value.bodyType !== 'form') return []
    return parseFormBody(form.value.body || '').map((pair) => ({ ...pair, enabled: true }))
  },
  set(fields) {
    form.value.body = fields
      .filter((field) => field.key || field.value)
      .map((field) => `${encodeFormPart(field.key)}=${encodeFormPart(field.value)}`)
      .join('&')
  },
})

const gqlQuery = ref('')
const gqlVarsText = ref('')
const gqlVarsError = ref('')
let gqlSyncing = false

function loadGraphqlBody() {
  if (form.value.bodyType !== 'graphql') return
  gqlSyncing = true
  try {
    const parsed = JSON.parse(form.value.body || '{}')
    gqlQuery.value = typeof parsed.query === 'string' ? parsed.query : ''
    gqlVarsText.value =
      parsed.variables && Object.keys(parsed.variables).length
        ? JSON.stringify(parsed.variables, null, 2)
        : ''
    gqlVarsError.value = ''
  } catch {
    gqlQuery.value = form.value.body || ''
    gqlVarsText.value = ''
  } finally {
    gqlSyncing = false
  }
}

/**
 * 解析 GraphQL 变量输入框。
 *
 * 变量区是用户手写的，单引号 / 尾逗号 / 全角标点很常见：严格 JSON 失败后按宽松规则再试一次，
 * 两种都失败才提示并按空对象发送（此前只要不是严格 JSON 就静默清空变量，容易发出错误请求而不自知）。
 */
function readGqlVariables(text: string): { value: Record<string, unknown> | null; error: string } {
  let parsed: unknown
  try {
    parsed = JSON.parse(text)
  } catch {
    try {
      parsed = parseLooseJson(text).value
    } catch {
      return { value: null, error: '变量不是合法 JSON，已按空对象发送' }
    }
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return { value: null, error: '变量需为 JSON 对象，已按空对象发送' }
  }
  return { value: parsed as Record<string, unknown>, error: '' }
}

function applyGraphqlBody() {
  if (gqlSyncing || form.value.bodyType !== 'graphql') return
  let variables: Record<string, unknown> = {}
  const text = gqlVarsText.value.trim()
  if (text) {
    const parsed = readGqlVariables(text)
    gqlVarsError.value = parsed.error
    if (parsed.value) variables = parsed.value
  } else {
    gqlVarsError.value = ''
  }
  form.value.body = JSON.stringify({ query: gqlQuery.value, variables })
}

watch([gqlQuery, gqlVarsText], applyGraphqlBody)

watch(
  () => form.value.bodyType,
  (type, previous) => {
    if (type === previous) return
    // 切走前先记住旧类型的 Body，再恢复目标类型上次的内容
    if (previous) rememberBodyDraft(previous, form.value.body ?? '')
    const draft = bodyDrafts.value[type]
    form.value.body = draft !== undefined ? draft : type === 'multipart' ? '[]' : ''
    if (type === 'graphql') loadGraphqlBody()
  },
)

/* ---------- Cookie 管理 ---------- */
const cookieOpen = ref(false)
const cookieLoading = ref(false)
const cookies = ref<CookieItem[]>([])

async function openCookies() {
  cookieOpen.value = true
  await loadCookies()
}

async function loadCookies() {
  cookieLoading.value = true
  try {
    cookies.value = await api.cookieList()
  } catch (e) {
    message.error(String(e))
  } finally {
    cookieLoading.value = false
  }
}

async function removeCookie(id: number) {
  await api.cookieDelete(id)
  await loadCookies()
  message.success('已删除 Cookie')
}

function clearCookies() {
  Modal.confirm({
    title: '清空本机全部 Cookie？',
    content: '清空后需要重新登录才能恢复会话态，项目与接口配置不受影响。',
    okText: '清空',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.cookieClear()
      await loadCookies()
      message.success('已清空 Cookie')
    },
  })
}

interface HeaderPreset {
  id: number
  group: string
  key: string
  value: string
}

const headerPresets: HeaderPreset[] = [
  { id: 1, group: '常用', key: 'Accept', value: 'application/json' },
  { id: 2, group: '常用', key: 'Content-Type', value: 'application/json' },
  { id: 3, group: '常用', key: 'User-Agent', value: 'AstroMan/1.0' },
  { id: 4, group: '常用', key: 'Cache-Control', value: 'no-cache' },
  { id: 5, group: '常用', key: 'Connection', value: 'keep-alive' },
  { id: 6, group: '认证', key: 'Authorization', value: 'Bearer {{token}}' },
  { id: 7, group: '认证', key: 'Authorization', value: 'Basic {{credentials}}' },
  { id: 8, group: '认证', key: 'X-Api-Key', value: '{{api_key}}' },
  { id: 9, group: '认证', key: 'X-Auth-Token', value: '{{token}}' },
  { id: 10, group: '内容协商', key: 'Accept', value: 'text/html,application/xhtml+xml' },
  { id: 11, group: '内容协商', key: 'Accept-Encoding', value: 'gzip, deflate, br' },
  { id: 12, group: '内容协商', key: 'Accept-Language', value: 'zh-CN,zh;q=0.9' },
  { id: 13, group: '内容协商', key: 'Content-Type', value: 'application/x-www-form-urlencoded' },
  { id: 14, group: '内容协商', key: 'Content-Type', value: 'multipart/form-data' },
  { id: 15, group: '客户端信息', key: 'Origin', value: '{{base_url}}' },
  { id: 16, group: '客户端信息', key: 'Referer', value: '{{base_url}}/' },
  { id: 17, group: '客户端信息', key: 'Cookie', value: 'session={{session_id}}' },
  { id: 18, group: '客户端信息', key: 'X-Requested-With', value: 'XMLHttpRequest' },
  { id: 19, group: '客户端信息', key: 'X-Request-Id', value: '{{uuid}}' },
  { id: 20, group: '条件请求', key: 'If-None-Match', value: '{{etag}}' },
  { id: 21, group: '条件请求', key: 'If-Modified-Since', value: '{{last_modified}}' },
]

const headerGroups = computed(() => {
  const groups: { label: string; items: HeaderPreset[] }[] = []
  for (const preset of headerPresets) {
    let group = groups.find((item) => item.label === preset.group)
    if (!group) {
      group = { label: preset.group, items: [] }
      groups.push(group)
    }
    group.items.push(preset)
  }
  return groups
})

function applyHeaderPreset(id: number) {
  const preset = headerPresets.find((item) => item.id === id)
  if (!preset) return
  const existing = form.value.headers.find(
    (item) => item.key.trim().toLowerCase() === preset.key.toLowerCase(),
  )
  if (existing) {
    existing.value = preset.value
    existing.enabled = true
  } else {
    form.value.headers.push({ key: preset.key, value: preset.value, enabled: true })
  }
  if (preset.key.toLowerCase() === 'content-type' && form.value.bodyType === 'none') {
    if (preset.value.includes('json')) form.value.bodyType = 'json'
    else if (preset.value.includes('urlencoded')) form.value.bodyType = 'form'
  }
  message.success(`已加入 ${preset.key}`)
}

// 连续快速切标签会并发触发 loadRequest，只让最后一次加载落地，
// 否则先发出的旧请求返回时会把上一个接口的详情写回面板
let loadToken = 0
/** 组件实例是否已卸载：后台请求结束时不再碰已销毁的视图 */
let disposed = false

async function loadRequest(id: number) {
  const token = ++loadToken
  if (!id) {
    loading.value = false
    return
  }
  // 切走之前，把当前接口的现场存下来
  const previousId = form.value.id
  if (previousId && previousId !== id) saveSnapshot(previousId)

  loading.value = true
  hydrating = true
  // 先清响应再拉详情：切标签立即可见空白，也不会把上一条的响应带过来
  resetResponseState()
  try {
    const detail = await api.requestGet(id)
    if (token !== loadToken) return
    if (!detail.auth) detail.auth = emptyAuth()
    // 先恢复各类型草稿，再赋值，避免 bodyType watcher 用空草稿覆盖当前 Body
    bodyDrafts.value = parseBodyDrafts(detail.bodyMeta)
    if (detail.bodyType && detail.bodyType !== 'none') {
      bodyDrafts.value = { ...bodyDrafts.value, [detail.bodyType]: detail.body ?? '' }
    }
    form.value = detail
    revealActiveCollection()
    if (detail.bodyType === 'graphql') loadGraphqlBody()
    if (detail.protocol === 'graphql') void loadCachedGraphqlSchema()
    formVersion = 0
    savedVersion = 0
    autoState.value = 'saved'
    tabStore.ensureProject(projectId.value)
    const opened = tabStore.open({
      id,
      name: detail.name || '未命名请求',
      method: detail.method,
    })
    if (!opened) {
      message.warning(`最多同时打开 ${MAX_REQUEST_TABS} 个接口，请先关闭部分标签`)
    }
    revealActiveTab()
    // 记住本接口，返回项目页时自动定位
    rememberLastRequest(projectId.value, {
      id,
      collectionId: detail.collectionId,
      name: detail.name,
      method: detail.method,
    })
    await loadRuns()
    if (token !== loadToken) return

    // 优先恢复内存现场；没有现场时从最近一条运行记录有损恢复
    const snapshot = workspace.get(id)
    if (snapshot) {
      restoreSnapshot(snapshot)
      if (snapshot.expandedRunId) void ensureRunDetail(snapshot.expandedRunId)
      if (snapshot.diffOpen && snapshot.diffBaseRunId && !snapshot.diffUseCustom) {
        void ensureRunDetail(snapshot.diffBaseRunId)
      }
    } else if (runs.value[0] && shouldRestoreFromRun(id)) {
      await restoreRunAsResult(runs.value[0])
      if (token !== loadToken) return
    }

    // 在途请求属于当前接口：恢复“执行中”状态；真正的 Promise 在发起它的闭包里
    const inflight = workspace.inflightOf(id)
    if (inflight) requestKey.value = inflight.requestKey
  } catch (e) {
    if (token !== loadToken) return
    tabStore.close(id)
    message.error(String(e))
  } finally {
    if (token === loadToken) {
      loading.value = false
      hydrating = false
    }
  }
}

/* ---------- 左侧接口文件树：按集合层级嵌套，可折叠；只展示当前项目 ---------- */
const quickOptions = ref<RequestSearchHit[]>([])
const sideTree = ref<CollectionNode[]>([])
/** 当前侧栏数据所属项目，项目切换时用来作废旧数据 */
const sideProjectId = ref(0)
const apiSideOpen = ref(localStorage.getItem('astroman:request:side') !== '0')
const apiSideQuery = ref('')
/** 展开的集合 id（按项目持久化） */
const sideExpanded = reactive(new Set<number>())
let sideDataToken = 0

interface SideRow {
  key: string
  kind: 'collection' | 'request'
  id: number
  depth: number
  name: string
  expanded?: boolean
  count?: number
  method?: string
  request?: RequestSearchHit
}

const sideExpandedKey = (pid: number) => `astroman:request:side-expanded:${pid}`

function persistSideExpanded() {
  if (!sideProjectId.value) return
  try {
    localStorage.setItem(sideExpandedKey(sideProjectId.value), JSON.stringify([...sideExpanded]))
  } catch {
    /* 隐私模式忽略 */
  }
}

function restoreSideExpanded(pid: number) {
  sideExpanded.clear()
  try {
    const raw = localStorage.getItem(sideExpandedKey(pid))
    if (raw) {
      for (const id of JSON.parse(raw) as unknown[]) {
        if (typeof id === 'number') sideExpanded.add(id)
      }
    }
  } catch {
    /* 损坏的缓存忽略 */
  }
}

function toggleApiSide() {
  apiSideOpen.value = !apiSideOpen.value
  localStorage.setItem('astroman:request:side', apiSideOpen.value ? '1' : '0')
}

function toggleSideCollection(id: number) {
  if (sideExpanded.has(id)) sideExpanded.delete(id)
  else sideExpanded.add(id)
  persistSideExpanded()
}

/** 在集合树里找从根到目标集合的路径 */
function findCollectionPath(
  nodes: CollectionNode[],
  id: number,
  trail: CollectionNode[] = [],
): CollectionNode[] | null {
  for (const node of nodes) {
    const next = [...trail, node]
    if (node.id === id) return next
    const hit = findCollectionPath(node.children ?? [], id, next)
    if (hit) return hit
  }
  return null
}

function countRequestsInCollection(
  node: CollectionNode,
  reqsByCol: Map<number, RequestSearchHit[]>,
): number {
  let total = reqsByCol.get(node.id)?.length ?? 0
  for (const child of node.children ?? []) total += countRequestsInCollection(child, reqsByCol)
  return total
}

/** 展开当前接口所在的集合及其所有上级目录 */
function revealActiveCollection() {
  const collectionId = form.value.collectionId
  if (!collectionId || !sideTree.value.length) return
  const path = findCollectionPath(sideTree.value, collectionId)
  if (!path) return
  let changed = false
  for (const node of path) {
    if (!sideExpanded.has(node.id)) {
      sideExpanded.add(node.id)
      changed = true
    }
  }
  if (changed) persistSideExpanded()
}

function revealCollection(collectionId: number) {
  const path = findCollectionPath(sideTree.value, collectionId)
  if (!path) return
  let changed = false
  for (const node of path) {
    if (!sideExpanded.has(node.id)) {
      sideExpanded.add(node.id)
      changed = true
    }
  }
  if (changed) persistSideExpanded()
}

const sideRows = computed<SideRow[]>(() => {
  const keyword = apiSideQuery.value.trim().toLowerCase()
  const reqsByCol = new Map<number, RequestSearchHit[]>()
  for (const item of quickOptions.value) {
    const list = reqsByCol.get(item.collectionId)
    if (list) list.push(item)
    else reqsByCol.set(item.collectionId, [item])
  }

  interface FilteredNode {
    node: CollectionNode
    children: FilteredNode[]
    requests: RequestSearchHit[]
  }

  const matchesRequest = (item: RequestSearchHit) =>
    item.name.toLowerCase().includes(keyword) ||
    item.url.toLowerCase().includes(keyword) ||
    item.method.toLowerCase().includes(keyword)

  const build = (node: CollectionNode, showAll: boolean): FilteredNode | null => {
    const allRequests = reqsByCol.get(node.id) ?? []
    const children = node.children ?? []
    if (!keyword || showAll) {
      return {
        node,
        children: children
          .map((child) => build(child, true))
          .filter((child): child is FilteredNode => child !== null),
        requests: allRequests,
      }
    }
    if (node.name.toLowerCase().includes(keyword)) {
      // 目录名命中：整个目录（含子目录与接口）都展示
      return {
        node,
        children: children
          .map((child) => build(child, true))
          .filter((child): child is FilteredNode => child !== null),
        requests: allRequests,
      }
    }
    const matchedRequests = allRequests.filter(matchesRequest)
    const matchedChildren = children
      .map((child) => build(child, false))
      .filter((child): child is FilteredNode => child !== null)
    if (!matchedRequests.length && !matchedChildren.length) return null
    return { node, children: matchedChildren, requests: matchedRequests }
  }

  const rows: SideRow[] = []
  const walk = (entry: FilteredNode, depth: number) => {
    const expanded = keyword ? true : sideExpanded.has(entry.node.id)
    rows.push({
      key: `c-${entry.node.id}`,
      kind: 'collection',
      id: entry.node.id,
      depth,
      name: entry.node.name,
      expanded,
      count: countRequestsInCollection(entry.node, reqsByCol),
    })
    if (!expanded) return
    for (const child of entry.children) walk(child, depth + 1)
    for (const req of entry.requests) {
      rows.push({
        key: `r-${req.id}`,
        kind: 'request',
        id: req.id,
        depth: depth + 1,
        name: req.name,
        method: req.method,
        request: req,
      })
    }
  }
  for (const node of sideTree.value) {
    const entry = build(node, false)
    if (entry) walk(entry, 0)
  }
  return rows
})

/** 新建 / 导入弹窗里的集合下拉选项（带缩进） */
const collectionOptionList = computed(() => {
  const options: { id: number; label: string; name: string }[] = []
  const walk = (nodes: CollectionNode[], depth: number) => {
    for (const node of nodes) {
      options.push({ id: node.id, label: `${'　'.repeat(depth)}${node.name}`, name: node.name })
      walk(node.children ?? [], depth + 1)
    }
  }
  walk(sideTree.value, 0)
  return options
})

const sideCollectionCount = computed(() => {
  let count = 0
  const walk = (nodes: CollectionNode[]) => {
    for (const node of nodes) {
      count += 1
      walk(node.children ?? [])
    }
  }
  walk(sideTree.value)
  return count
})

/** 同步项目 store：项目名称、当前项目、集合树（供工具栏 / AI 体检 / 环境抽屉使用） */
async function syncProjectStore(pid: number, tree: CollectionNode[]) {
  try {
    if (!store.projects.some((p) => p.id === pid)) await store.loadProjects()
  } catch {
    /* 项目列表拉取失败不阻塞工作区 */
  }
  if (pid !== projectId.value) return
  store.tree = tree
  const found = store.projects.find((p) => p.id === pid)
  if (found && store.currentProject?.id !== pid) store.currentProject = found
}

/** 打开 /project/:id 时：若该项目已有打开的标签页，直接恢复到上次的接口 */
function maybeOpenProjectTab(pid: number) {
  if (route.name !== 'project' || pid !== projectId.value) return
  tabStore.ensureProject(pid)
  const exists = (id: number) => quickOptions.value.some((item) => item.id === id)
  const preferred = tabStore.tabs.find((tab) => tab.id === tabStore.activeId && exists(tab.id))
  const candidate = preferred ?? tabStore.tabs.find((tab) => exists(tab.id))
  if (!candidate) return
  if (!tabStore.canOpen(candidate.id)) return
  router.replace({ name: 'request', params: { id: candidate.id }, query: { projectId: pid } })
}

async function loadSidebarData() {
  const pid = projectId.value
  const token = ++sideDataToken
  if (!pid) {
    sideTree.value = []
    quickOptions.value = []
    sideProjectId.value = 0
    sideExpanded.clear()
    return
  }
  // 切换到另一个项目时先从画面上清掉上一个项目的接口，避免张冠李戴
  const projectChanged = sideProjectId.value !== pid
  if (projectChanged) {
    quickOptions.value = []
    sideTree.value = []
    apiSideQuery.value = ''
    sideExpanded.clear()
    sideProjectId.value = pid
  }
  try {
    const [tree, options] = await Promise.all([
      api.collectionTree(pid),
      api.requestOptions(pid),
    ])
    if (token !== sideDataToken) return
    // 请求发出期间可能已经切到别的项目，旧响应直接丢弃
    if (pid !== projectId.value) return
    sideTree.value = tree
    quickOptions.value = options
    sideProjectId.value = pid
    if (projectChanged) restoreSideExpanded(pid)
    revealActiveCollection()
    await syncProjectStore(pid, tree)
    if (token !== sideDataToken) return
    maybeOpenProjectTab(pid)
  } catch {
    if (token !== sideDataToken) return
    sideTree.value = []
    quickOptions.value = []
  }
}

function sideOpenRequest(id: number) {
  if (id === requestId.value) return
  if (!tabStore.canOpen(id)) {
    message.warning(`最多同时打开 ${MAX_REQUEST_TABS} 个接口，请先关闭部分标签`)
    return
  }
  switchTab(id)
}

/* ---------- 侧栏：新建接口 / 集合 / 导入 ---------- */
const sideModalOpen = ref(false)
const sideModalMode = ref<'request' | 'collection'>('request')
const sideModalName = ref('')
const sideModalMethod = ref('GET')
const sideModalCollectionId = ref<number | undefined>(undefined)
const sideModalParentId = ref(0)
const sideSaving = ref(false)

const sideCurlOpen = ref(false)
const sideCurlText = ref('')
const sideCurlCollectionId = ref<number | undefined>(undefined)

const sideImporting = ref(false)

function openCreateRequest(collectionId?: number) {
  sideModalMode.value = 'request'
  sideModalName.value = '新建请求'
  sideModalMethod.value = 'GET'
  sideModalCollectionId.value = collectionId ?? form.value.collectionId ?? collectionOptionList.value[0]?.id
  sideModalOpen.value = true
  nextTick(() => {
    const input = document.querySelector<HTMLInputElement>('.side-modal-form .side-name-input input')
    input?.focus()
    input?.select()
  })
}

function openCreateCollection(parentId = 0) {
  sideModalMode.value = 'collection'
  sideModalName.value = ''
  sideModalParentId.value = parentId
  sideModalOpen.value = true
}

function onSideCreateMenu({ key }: { key: string | number }) {
  if (key === 'collection') openCreateCollection(0)
  else if (key === 'curl') openSideCurl()
  else openCreateRequest()
}

async function submitSideCreate() {
  const name = sideModalName.value.trim()
  if (!name) {
    message.warning('请输入名称')
    return
  }
  sideSaving.value = true
  try {
    if (sideModalMode.value === 'collection') {
      const created = await api.collectionCreate(projectId.value, sideModalParentId.value || null, name)
      sideModalOpen.value = false
      await loadSidebarData()
      revealCollection(created.id)
      void store.refreshTree(projectId.value).catch(() => {})
      message.success('已创建集合')
      return
    }
    if (!sideModalCollectionId.value) {
      message.warning('请先选择所属集合')
      return
    }
    const collectionId = sideModalCollectionId.value
    const payload = {
      collectionId,
      name,
      method: sideModalMethod.value,
      url: '{{base_url}}/',
      headers: [],
      params: [],
      bodyType: 'none',
      body: '',
      preScript: '',
      postScript: '',
      assertions: '',
    }
    const saved = await api.requestSave(payload)
    sideModalOpen.value = false
    await loadSidebarData()
    revealCollection(collectionId)
    void store.refreshTree(projectId.value).catch(() => {})
    message.success('已创建接口')
    if (saved.id) sideOpenRequest(saved.id)
  } catch (e) {
    message.error(String(e))
  } finally {
    sideSaving.value = false
  }
}

function openSideCurl() {
  sideCurlText.value = ''
  sideCurlCollectionId.value = form.value.collectionId ?? collectionOptionList.value[0]?.id
  sideCurlOpen.value = true
}

async function submitSideCurl() {
  if (!sideCurlText.value.trim()) {
    message.warning('请先粘贴 cURL 命令')
    return
  }
  sideSaving.value = true
  try {
    const parsed = await api.curlParse(sideCurlText.value)
    let collectionId = sideCurlCollectionId.value
    if (!collectionId) {
      const created = await api.collectionCreate(projectId.value, null, 'cURL 导入')
      collectionId = created.id
    }
    const saved = await api.requestSave({
      collectionId,
      name: parsed.name,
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
    sideCurlOpen.value = false
    await loadSidebarData()
    revealCollection(collectionId)
    void store.refreshTree(projectId.value).catch(() => {})
    if (parsed.warnings?.length) message.warning(parsed.warnings.join('；'))
    message.success('已导入请求')
    if (saved.id) sideOpenRequest(saved.id)
  } catch (e) {
    message.error(String(e))
  } finally {
    sideSaving.value = false
  }
}

/** 记住导入前已有的集合，导入后自动展开新出现的目录 */
function collectCollectionIds(nodes: CollectionNode[], out = new Set<number>()): Set<number> {
  for (const node of nodes) {
    out.add(node.id)
    collectCollectionIds(node.children ?? [], out)
  }
  return out
}

async function refreshAfterSideImport(hadIds: Set<number>, extra?: () => Promise<void> | void) {
  if (extra) await extra()
  await loadSidebarData()
  let expandedNew = false
  for (const id of collectCollectionIds(sideTree.value)) {
    if (!hadIds.has(id)) {
      sideExpanded.add(id)
      expandedNew = true
    }
  }
  if (expandedNew) persistSideExpanded()
  void store.refreshTree(projectId.value).catch(() => {})
}

async function importSideInterfaceFile() {
  try {
    const path = await open({
      title: '导入 Postman / Apifox / HAR 接口文件',
      multiple: false,
      filters: [{ name: 'JSON / HAR 文件', extensions: ['json', 'har'] }],
    })
    if (!path) return
    sideImporting.value = true
    const hadIds = collectCollectionIds(sideTree.value)
    await refreshAfterSideImport(hadIds, async () => {
      await api.apiImport(path, projectId.value)
      await store.refreshEnvironments(projectId.value)
      store.syncActiveEnvironment()
    })
    message.success('接口已导入到当前项目')
    if (String(path).toLowerCase().endsWith('.har')) {
      message.info('HAR 中 Authorization / Cookie 已默认停用，上传文件字段与 base64 请求体未导入', 6)
    }
  } catch (e) {
    message.error(String(e))
  } finally {
    sideImporting.value = false
  }
}

async function importSideOpenapiFile() {
  try {
    const path = await open({
      title: '导入 OpenAPI / Swagger 文档',
      multiple: false,
      filters: [{ name: 'OpenAPI JSON', extensions: ['json'] }],
    })
    if (!path) return
    sideImporting.value = true
    const hadIds = collectCollectionIds(sideTree.value)
    await refreshAfterSideImport(hadIds, async () => {
      await api.openapiImport(path, projectId.value)
    })
    message.success('已按 tag 导入到当前项目')
  } catch (e) {
    message.error(String(e))
  } finally {
    sideImporting.value = false
  }
}

async function importSideBrunoDir() {
  try {
    const path = await open({
      title: '选择 Bruno 集合目录',
      directory: true,
      multiple: false,
    })
    if (!path) return
    sideImporting.value = true
    const hadIds = collectCollectionIds(sideTree.value)
    await refreshAfterSideImport(hadIds, async () => {
      await api.brunoImport(String(path), projectId.value)
    })
    message.success('已从 Bruno 目录导入到当前项目')
  } catch (e) {
    message.error(String(e))
  } finally {
    sideImporting.value = false
  }
}

function onSideImportMenu({ key }: { key: string | number }) {
  if (sideImporting.value) return
  if (key === 'openapi') void importSideOpenapiFile()
  else if (key === 'bruno') void importSideBrunoDir()
  else if (key === 'curl') openSideCurl()
  else void importSideInterfaceFile()
}

/** 项目工具栏导入完成后刷新侧栏、环境与项目 store */
async function onProjectToolbarChanged() {
  const hadIds = collectCollectionIds(sideTree.value)
  await refreshAfterSideImport(hadIds, async () => {
    try {
      await store.refreshEnvironments(projectId.value)
      store.syncActiveEnvironment()
    } catch {
      /* 环境刷新失败不影响接口树 */
    }
  })
}

/* ---------- 集合 / 接口的更多操作（原项目详情页能力并入侧栏） ---------- */
const sideRenameOpen = ref(false)
const sideRenameTarget = ref<CollectionNode | null>(null)
const sideRenameName = ref('')

function findCollectionNode(nodes: CollectionNode[], id: number): CollectionNode | null {
  for (const node of nodes) {
    if (node.id === id) return node
    const hit = findCollectionNode(node.children ?? [], id)
    if (hit) return hit
  }
  return null
}

function subtreeCollectionIds(node: CollectionNode, out = new Set<number>()): Set<number> {
  out.add(node.id)
  for (const child of node.children ?? []) subtreeCollectionIds(child, out)
  return out
}

function requestsUnderCollection(node: CollectionNode): RequestSearchHit[] {
  const ids = subtreeCollectionIds(node)
  return quickOptions.value.filter((item) => ids.has(item.collectionId))
}

function onSideCollectionMenu(key: string | number, collectionId: number) {
  const node = findCollectionNode(sideTree.value, collectionId)
  if (!node) return
  if (key === 'child') openCreateCollection(node.id)
  else if (key === 'rename') {
    sideRenameTarget.value = node
    sideRenameName.value = node.name
    sideRenameOpen.value = true
    nextTick(() => {
      const input = document.querySelector<HTMLInputElement>('.ant-modal .side-name-input input, .ant-modal .side-name-input')
      input?.focus()
      if (input instanceof HTMLInputElement) input.select()
    })
  } else if (key === 'delete') confirmDeleteCollection(node)
}

async function submitSideRename() {
  const target = sideRenameTarget.value
  const name = sideRenameName.value.trim()
  if (!target) return
  if (!name) {
    message.warning('名称不能为空')
    return
  }
  sideSaving.value = true
  try {
    await api.collectionRename(target.id, name)
    sideRenameOpen.value = false
    await loadSidebarData()
    void store.refreshTree(projectId.value).catch(() => {})
    message.success('已重命名')
  } catch (e) {
    message.error(String(e))
  } finally {
    sideSaving.value = false
  }
}

function goAfterRequestRemoved(removedCurrent: boolean) {
  if (!removedCurrent) return
  const next = tabStore.activeId
  if (next) {
    router.push({
      name: 'request',
      params: { id: next },
      query: projectId.value ? { projectId: projectId.value } : {},
    })
  } else {
    router.push(projectId.value ? `/project/${projectId.value}` : '/')
  }
}

function confirmDeleteCollection(node: CollectionNode) {
  Modal.confirm({
    title: `删除集合「${node.name}」？`,
    content: '集合下的子集合和接口会一并删除，无法恢复。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      const pid = projectId.value
      const affected = requestsUnderCollection(node)
      const removedCurrent = affected.some((item) => item.id === requestId.value)
      await api.collectionDelete(node.id)
      for (const item of affected) {
        tabStore.close(item.id)
        workspace.forget(item.id)
        forgetLastRequest(pid, item.id)
      }
      sideExpanded.delete(node.id)
      persistSideExpanded()
      await loadSidebarData()
      void store.refreshTree(pid).catch(() => {})
      message.success('已删除集合')
      goAfterRequestRemoved(removedCurrent)
    },
  })
}

function onSideRequestMenu(key: string | number, id: number) {
  if (key !== 'delete') return
  const item = quickOptions.value.find((entry) => entry.id === id)
  if (!item) return
  Modal.confirm({
    title: `删除请求「${item.name}」？`,
    content: '该请求及其参数、请求头、Body 将被永久删除，无法恢复。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      const pid = projectId.value
      const removedCurrent = id === requestId.value
      await api.requestDelete(id)
      workspace.forget(id)
      tabStore.close(id)
      forgetLastRequest(pid, id)
      await loadSidebarData()
      message.success('已删除请求')
      goAfterRequestRemoved(removedCurrent)
    },
  })
}

onMounted(async () => {
  window.addEventListener('keydown', onGlobalKeydown)
  try {
    rtUnlisteners.push(
      await listen<RealtimeEvent>('realtime:event', (event) => onRealtimeEvent(event.payload)),
    )
    rtUnlisteners.push(
      await listen<RealtimeStatus>('realtime:status', (event) => onRealtimeStatus(event.payload)),
    )
  } catch {
    /* 非 Tauri 环境（如单测）没有事件系统，忽略 */
  }
  try {
    if (projectId.value) {
      const pid = projectId.value
      const envs = await api.envList(pid)
      if (pid === projectId.value) {
        store.environments = envs
        const active = envs.find((e) => e.isActive) ?? envs[0]
        envId.value = active?.id ?? null
      }
    }
  } catch (e) {
    message.error(String(e))
  }
  await loadRequest(requestId.value)
  await loadSidebarData()
})

// 组件被 keep-alive 缓存：切到另一个项目下的接口时 projectId(query) 会变化，
// 必须重新拉当前项目的集合树与接口列表，不能沿用上一个项目的缓存
watch(projectId, async (pid) => {
  void loadSidebarData()
  if (!pid) return
  try {
    const envs = await api.envList(pid)
    if (pid !== projectId.value) return
    store.environments = envs
    const active = envs.find((e) => e.isActive) ?? envs[0]
    envId.value = active?.id ?? null
  } catch {
    /* 环境加载失败不影响接口树 */
  }
})

// 同一项目内从请求页回到 /project/:id（或从其他页面再次进入项目工作区）时 projectId 不会变化，
// 需要在这里单独触发侧栏刷新与「恢复上次打开的标签」
watch(
  () => route.name,
  async (name) => {
    if (name !== 'project') return
    const pid = Number(route.params.id) || 0
    if (!pid) return
    if (sideProjectId.value === pid) maybeOpenProjectTab(pid)
    else await loadSidebarData()
  },
)

// 页面被 keep-alive 缓存：切到其他页面时 route.params 会变成 undefined，
// 只在当前确实停留在请求页且请求 id 变化时才重新加载，返回原请求时保留现场
let loadedRequestId = requestId.value
watch(
  () => (route.name === 'request' ? requestId.value : null),
  async (id) => {
    if (!id) {
      // 关闭最后一个标签回到 /project/:id 时重置，再次打开同一个接口也会重新加载并恢复标签
      if (route.name === 'project') loadedRequestId = 0
      return
    }
    if (id === loadedRequestId) return
    loadedRequestId = id
    // 路由已被其他入口（关闭标签、返回）带走了，作废还在排队的 switchTab
    switchToken++
    await flushSave()
    // 连续点击多个标签时，路由最终停在最后一个；前面排队的旧切换直接放弃
    if (requestId.value !== id) return
    await loadRequest(id)
  },
)

onBeforeRouteLeave(async () => {
  saveSnapshot()
  await flushSave()
})

onBeforeUnmount(() => {
  disposed = true
  window.removeEventListener('keydown', onGlobalKeydown)
  rtUnlisteners.splice(0).forEach((fn) => fn())
  void closeRealtime(true)
  saveSnapshot()
  if (bodySizeTimer) window.clearTimeout(bodySizeTimer)
  if (replaceTimer) window.clearTimeout(replaceTimer)
  if (fakerCountTimer) window.clearTimeout(fakerCountTimer)
  if (jsonCheckTimer) window.clearTimeout(jsonCheckTimer)
})

// 页面挂载期间，后台请求完成时自动回填；本组件自己发起的请求直接改视图，不重复回填
watch(
  () => workspace.snapshots[requestId.value]?.stamp ?? 0,
  (stamp, previous) => {
    if (!stamp || stamp === previous) return
    if (form.value.id !== requestId.value) return
    if (sendingRequestIds.has(requestId.value)) return
    const snapshot = workspace.get(requestId.value)
    if (!snapshot) return
    restoreSnapshot(snapshot)
    void loadRuns().then(() => {
      if (disposed || form.value.id !== requestId.value) return
      if (snapshot.diffOpen && snapshot.diffBaseRunId && !snapshot.diffUseCustom) {
        void ensureRunDetail(snapshot.diffBaseRunId)
      }
      if (!snapshot.expandedRunId) return
      expandedRunId.value = snapshot.expandedRunId
      void ensureRunDetail(snapshot.expandedRunId)
    })
  },
)

async function flushSave(): Promise<boolean> {
  if (saveTimer) {
    window.clearTimeout(saveTimer)
    saveTimer = undefined
  }
  return save(false)
}

/** 浅拷贝出参：大 Body 字符串按引用传递，不做 JSON 深拷贝 */
function buildSavePayload(): HttpRequestDetail {
  const current = form.value
  return {
    ...current,
    headers: current.headers.map((item) => ({ ...item })),
    params: current.params.map((item) => ({ ...item })),
    auth: { ...(current.auth ?? emptyAuth()) },
    bodyMeta: bodyMetaFor(current.bodyType),
  }
}

async function persist(showToast: boolean): Promise<boolean> {
  if (!form.value.id) return true
  if (!showToast && formVersion === savedVersion) {
    autoState.value = 'saved'
    return true
  }
  const version = formVersion
  saving.value = true
  autoState.value = 'saving'
  try {
    // 自动保存只需要「写进去」，不需要把整份详情再传回来（大 Body 往返很贵）
    await api.requestSaveQuick(buildSavePayload())
    savedVersion = version
    if (formVersion === version) {
      autoState.value = 'saved'
    } else {
      autoState.value = 'dirty'
      scheduleAutoSave()
    }
    syncTabMeta()
    // 左侧接口列表同步改名/方法/URL（不重新拉取，避免列表闪烁）
    const sideItem = quickOptions.value.find((item) => item.id === form.value.id)
    if (sideItem) {
      sideItem.name = form.value.name?.trim() || '未命名请求'
      sideItem.method = form.value.method
      sideItem.url = form.value.url || ''
    }
    if (showToast) message.success('已保存')
    return true
  } catch (e) {
    autoState.value = 'error'
    message.error(String(e))
    return false
  } finally {
    saving.value = false
  }
}

function save(showToast = true): Promise<boolean> {
  if (!form.value.id) return Promise.resolve(true)
  saveQueue = saveQueue.then(
    () => persist(showToast),
    () => persist(showToast),
  )
  return saveQueue
}

/** 标签过多出现横向滚动时，把当前激活标签滚进视野 */
function revealActiveTab() {
  nextTick(() => {
    const active = tabsScrollEl.value?.querySelector<HTMLElement>('.req-tab.active')
    active?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  })
}

// 连续点击不同标签时只认最后一次点击，避免慢保存把路由推回上一个标签
let switchToken = 0

async function switchTab(id: number) {
  if (id === requestId.value) return
  const token = ++switchToken
  await flushSave()
  if (token !== switchToken) return
  router.push({
    name: 'request',
    params: { id },
    query: projectId.value ? { projectId: projectId.value } : {},
  })
}

async function closeTab(id: number) {
  const isActive = id === requestId.value
  const next = tabStore.close(id)
  if (!isActive) return
  await flushSave()
  if (next) {
    router.push({
      name: 'request',
      params: { id: next },
      query: projectId.value ? { projectId: projectId.value } : {},
    })
  } else {
    router.push(`/project/${projectId.value}`)
  }
}

async function closeAllTabs() {
  await flushSave()
  tabStore.closeAll()
  router.push(`/project/${projectId.value}`)
}

function deleteRequest() {
  const id = form.value.id
  if (!id) return
  Modal.confirm({
    title: `删除请求「${form.value.name || '未命名请求'}」？`,
    content: '该请求及其参数、请求头、Body 将被永久删除，无法恢复。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.requestDelete(id)
      workspace.forget(id)
      forgetLastRequest(projectId.value, id)
      form.value.id = undefined
      tabStore.close(id)
      await loadSidebarData()
      message.success('已删除请求')
      const next = tabStore.activeId
      if (next) {
        router.push({
          name: 'request',
          params: { id: next },
          query: projectId.value ? { projectId: projectId.value } : {},
        })
      } else {
        router.push(projectId.value ? `/project/${projectId.value}` : '/')
      }
    },
  })
}

/** 执行出错时附上上下文，方便定位是哪一次发送、哪个环境 */
function execContext(stage: string) {
  const env = store.environments.find((item) => item.id === envId.value)
  return [
    { label: '阶段', value: stage },
    { label: '接口', value: form.value.name || '未命名请求' },
    { label: '请求', value: `${form.value.method} ${form.value.url || '（未填写 URL）'}` },
    { label: '环境', value: env?.name ?? '未选择' },
  ]
}

/* ---------- 接口实体（请求 / 返回字段树） ---------- */
const requestEntityCount = computed(() => {
  const doc = parseEntityDoc(form.value.requestEntity)
  return doc ? countEntityFields(doc) : 0
})
const responseEntityCount = computed(() => {
  const doc = parseEntityDoc(form.value.responseEntity)
  return doc ? countEntityFields(doc) : 0
})

/**
 * 手工发送成功后静默刷新实体。
 *
 * 后端已经把最新结构合并进数据库；这里再把本地尚未保存的说明 / 手工字段合并回来，
 * 避免因为一次发送把用户正在填的内容冲掉。批量 / 套件 / 压测不会走到这里。
 */
async function refreshEntitiesAfterSend(ownerId: number) {
  try {
    const entities = await api.requestEntitiesGet(ownerId)
    if (disposed || form.value.id !== ownerId) return
    const nextRequest = mergeEntityEdits(
      entities.requestEntity ?? null,
      parseEntityDoc(form.value.requestEntity),
    )
    const nextResponse = mergeEntityEdits(
      entities.responseEntity ?? null,
      parseEntityDoc(form.value.responseEntity),
    )
    const requestRaw = nextRequest ? serializeEntityDoc(nextRequest) : null
    const responseRaw = nextResponse ? serializeEntityDoc(nextResponse) : null
    if (requestRaw !== (form.value.requestEntity ?? null)) {
      form.value.requestEntity = requestRaw
    }
    if (responseRaw !== (form.value.responseEntity ?? null)) {
      form.value.responseEntity = responseRaw
    }
    if (entities.warnings.length) {
      message.warning(entities.warnings.slice(0, 3).join('；'))
    }
  } catch {
    // best-effort：实体刷新失败不影响本次请求结果
  }
}

/**
 * 回滚成功后替换当前表单。
 *
 * 后端在回滚时已经把快照写回数据库并生成了一条 restore 版本；这里只同步内存，
 * 关掉自动保存并抬高 hydrating，避免「打开页面又写一个相同版本」。
 */
async function onRevisionRestored(detail: HttpRequestDetail) {
  if (!detail.id || detail.id !== form.value.id) return
  if (saveTimer) {
    window.clearTimeout(saveTimer)
    saveTimer = undefined
  }
  hydrating = true
  try {
    bodyDrafts.value = parseBodyDrafts(detail.bodyMeta)
    if (detail.bodyType && detail.bodyType !== 'none') {
      bodyDrafts.value = { ...bodyDrafts.value, [detail.bodyType]: detail.body ?? '' }
    }
    form.value = detail
    if (!form.value.auth) form.value.auth = emptyAuth()
    formVersion = 0
    savedVersion = 0
    if (detail.bodyType === 'graphql') loadGraphqlBody()
    syncTabMeta()
    await nextTick()
  } finally {
    hydrating = false
  }
  autoState.value = 'saved'
}

/** 点发送：水滴从发送按钮飞到右侧响应面板，给跨区域动作一个落点 */
function onSendClick(event: MouseEvent) {
  if (isRealtime.value) {
    void connectRealtime()
    return
  }
  const source = event.currentTarget instanceof Element ? event.currentTarget : null
  const target = document.querySelector('.res-pane') ?? document.querySelector('.panes')
  if (source && target) flyDroplet(source, target)
  void send()
}

async function send() {
  if (!form.value.url.trim()) {
    message.warning('请填写 URL')
    return
  }
  // 请求体超过硬上限直接拒发：Rust 侧 execute_with 也会兜一次，
  // 这里先拦是为了不让前置脚本白跑一遍
  const plannedBytes = bodyBytes(form.value.body)
  if (bodySizeLevel(plannedBytes) === 'blocked') {
    message.error(
      `请求体 ${fmtSize(plannedBytes)} 超过 ${fmtSize(REQUEST_BODY_MAX_BYTES)} 上限，未发送；请改用文件上传或拆分请求`,
    )
    return
  }
  // JSON 正文不合规范时先确认：发出去大概率被服务端 400，但确实有人要发原始文本
  if (form.value.bodyType === 'json' && form.value.body.trim()) {
    const issue = checkJsonTemplate(form.value.body)
    if (issue) {
      const looseFixes =
        issue.kind === 'loose' ? issue.repairs.filter((item) => item !== 'bigNumber') : []
      const detail =
        issue.kind === 'loose'
          ? `当前正文不是标准 JSON（${describeLooseRepairs(looseFixes.length ? looseFixes : issue.repairs)}），可用「格式化 JSON」先修正`
          : `JSON 语法错误：${issue.message}`
      const go = await new Promise<boolean>((resolve) => {
        Modal.confirm({
          title: 'JSON 格式有误，仍要发送？',
          content: `${detail}。服务端大概率返回 400。`,
          okText: '仍然发送',
          okType: 'danger',
          cancelText: '返回修改',
          onOk: () => resolve(true),
          onCancel: () => resolve(false),
        })
      })
      if (!go) return
    }
  }
  // 记住发起时的接口与关键配置：中途切标签后，后台请求仍按发起时的口径完成
  const ownerId = form.value.id
  const ownerName = form.value.name
  const ownerAuth = form.value.auth ?? null
  const preCode = form.value.preScript?.trim()
  const postCode = form.value.postScript?.trim()
  const ownerEnvId = envId.value
  const ownerRequestKey = `req-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`
  const ownerRetry = {
    enabled: retryEnabled.value,
    maxAttempts: retryMaxAttempts.value,
    allowNonIdempotent: retryAllowNonIdempotent.value,
  }

  if (ownerId) sendingRequestIds.add(ownerId)
  result.value = null
  resultSource.value = 'none'
  restoredRunId.value = null
  wasCancelled.value = false
  // 每次发送一个新标识：重试/重定向都在同一标识下，取消时能一次打中
  requestKey.value = ownerRequestKey
  if (ownerId) workspace.markInflight(ownerId, ownerRequestKey)
  const turn: RequestTurnState = { logs: [], assertions: [], error: '', ms: 0 }
  resetScriptOutput()
  // 先清掉内存现场的旧响应，避免发送过程中切回来看到上一次的结果
  if (ownerId) {
    workspace.save(ownerId, {
      result: null,
      turn: { ...turn },
      resultSource: 'none',
      restoredRunId: null,
      responseTab: responseTab.value,
      bodyView: bodyView.value,
      activeTab: activeTab.value,
      bodyAbsPath: bodyAbsPath.value,
      bodyPreviewError: bodyPreviewError.value,
    })
  }

  const commitTurn = () => {
    if (disposed || form.value.id !== ownerId) return
    scriptLogs.value = turn.logs.slice()
    scriptAssertions.value = turn.assertions.slice()
    scriptError.value = turn.error
    scriptMs.value = turn.ms
  }

  try {
    const envVars = activeEnvVars()
    const request: ScriptRequest = {
      method: form.value.method,
      url: form.value.url,
      headers: kvToMap(form.value.headers),
      params: kvToMap(form.value.params),
      bodyType: form.value.bodyType,
      body: form.value.body ?? '',
    }
    let outgoing = request
    const envScript = store.environments.find((item) => item.id === ownerEnvId)?.script?.trim()
    if (envScript) {
      const envResult = await runScriptJob({
        phase: 'env',
        code: envScript,
        request,
        env: envVars,
        vars: listRuntimeVars(),
      })
      turn.logs.push(...envResult.logs)
      turn.ms += envResult.durationMs
      turn.error = envResult.error ?? ''
      commitTurn()
      if (envResult.logs.length) responseTab.value = 'tests'
      if (envResult.error) {
        if (ownerId) {
          workspace.save(ownerId, { turn: { ...turn }, resultSource: 'none' })
        }
        if (!disposed && form.value.id === ownerId) {
          errorDialog.show({
            title: '环境脚本执行失败',
            error: envResult.error,
            context: execContext('环境脚本'),
          })
        }
        return
      }
      setRuntimeVars(envResult.vars)
      outgoing = envResult.request
    }

    if (preCode) {
      const preResult = await runScriptJob({
        phase: 'pre',
        code: preCode,
        request: outgoing,
        env: envVars,
        vars: listRuntimeVars(),
      })
      turn.logs.push(...preResult.logs)
      turn.ms += preResult.durationMs
      turn.error = preResult.error ?? ''
      commitTurn()
      if (preResult.logs.length) responseTab.value = 'tests'
      if (preResult.error) {
        if (ownerId) {
          workspace.save(ownerId, { turn: { ...turn }, resultSource: 'none' })
        }
        if (!disposed && form.value.id === ownerId) {
          errorDialog.show({
            title: '前置脚本执行失败',
            error: preResult.error,
            context: execContext('前置脚本'),
          })
        }
        return
      }
      setRuntimeVars(preResult.vars)
      outgoing = preResult.request
    }

    const payload: SendRequestPayload = {
      requestId: ownerId ?? null,
      name: ownerName,
      method: outgoing.method,
      url: renderRuntimeVars(outgoing.url),
      headers: mapToItems(outgoing.headers).map((item) => ({
        ...item,
        value: renderRuntimeVars(item.value),
      })),
      params: mapToItems(outgoing.params).map((item) => ({
        ...item,
        value: renderRuntimeVars(item.value),
      })),
      bodyType: outgoing.bodyType,
      body: renderRuntimeVars(outgoing.body),
      envId: ownerEnvId,
      insecure: insecure.value,
      timeoutMs: 30000,
      auth: ownerAuth,
      cookieEnabled: true,
      // v1.0.8：让后端能定位到这条在途请求（「停止」按钮依赖它）
      requestKey: ownerRequestKey,
      protocol: protocol.value === 'auto' ? null : protocol.value,
      followRedirects: followRedirects.value,
      retry: ownerRetry,
    }

    const incoming = await api.sendRequest(payload)
    const stillOwner = !disposed && form.value.id === ownerId

    // 无论用户是否还在当前接口，都先把实时响应写进内存现场
    if (ownerId) {
      workspace.save(ownerId, {
        result: incoming,
        turn: { ...turn },
        resultSource: 'live',
        restoredRunId: null,
        ...(stillOwner
          ? {
              responseTab: responseTab.value,
              bodyView: bodyView.value,
              activeTab: activeTab.value,
              bodyAbsPath: bodyAbsPath.value,
              bodyPreviewError: bodyPreviewError.value,
            }
          : {}),
      })
      workspace.clearInflight(ownerId)
    }

    if (stillOwner) {
      result.value = incoming
      resultSource.value = 'live'
      restoredRunId.value = null
      wasCancelled.value = incoming.cancelled === true
      commitTurn()

      // 用户主动停止：不是错误，用 info 提示即可，不弹错误框
      if (wasCancelled.value) {
        message.info('已停止本次请求')
      } else if (incoming.error) {
        // 超时、DNS、TLS、连接被拒等执行期错误会放在 result.error，直接弹窗展示完整原因
        errorDialog.show({
          title: '请求发送失败',
          error: incoming.error,
          context: execContext('发送请求'),
        })
      }
      // 手工发送成功：后端已在 record_run 旁路同步实体，这里静默刷新页签
      if (ownerId && !incoming.error && !incoming.cancelled) {
        void refreshEntitiesAfterSend(ownerId)
      }
    }

    if (postCode) {
      const postResult = await runScriptJob({
        phase: 'post',
        code: postCode,
        request: outgoing,
        response: incoming,
        env: envVars,
        vars: listRuntimeVars(),
      })
      if (!postResult.error) setRuntimeVars(postResult.vars)
      turn.logs.push(...postResult.logs)
      turn.assertions = postResult.assertions
      turn.ms += postResult.durationMs
      turn.error = postResult.error ?? ''
      if (!disposed && form.value.id === ownerId) {
        commitTurn()
        if (postResult.error) {
          errorDialog.show({
            title: '后置脚本执行失败',
            error: postResult.error,
            context: execContext('后置脚本'),
          })
        }
        if (postResult.assertions.length || postResult.logs.length || postResult.error) {
          responseTab.value = 'tests'
        }
      }
      // 后置脚本的日志与断言也写进现场
      if (ownerId) {
        workspace.save(ownerId, {
          turn: { ...turn },
          ...(!disposed && form.value.id === ownerId
            ? { responseTab: responseTab.value, bodyView: bodyView.value }
            : {}),
        })
      }
    }
  } catch (e) {
    // 已经切到别的接口：旧请求的错误不再打扰当前接口
    if (!disposed && form.value.id === ownerId) {
      errorDialog.show({
        title: '请求执行失败',
        error: e,
        context: execContext('请求执行'),
      })
    }
  } finally {
    if (ownerId) {
      sendingRequestIds.delete(ownerId)
      workspace.clearInflight(ownerId)
    }
    // 切标签后可能已经在新接口上发起请求，别把新请求的「发送中」状态提前关掉
    if (form.value.id === ownerId && !disposed) {
      scriptVars.value = listRuntimeVars()
    }
  }
  if (!disposed && form.value.id === ownerId) await loadRuns()
}

/* ---------- v1.0.8：停止在途请求 ---------- */
const cancelling = ref(false)

async function cancelSend() {
  // 以当前接口的在途标识为准：切走再切回后，requestKey 可能已被别的接口覆盖
  const id = form.value.id
  const key = (id ? workspace.inflightOf(id)?.requestKey : '') || requestKey.value
  if (!key || cancelling.value) return
  cancelling.value = true
  try {
    // 返回 false 说明请求刚好结束了，静默忽略即可
    await api.httpCancel(key)
  } catch (e) {
    errorDialog.show({ title: '停止请求失败', error: e, context: { 操作: 'http_cancel' } })
  } finally {
    cancelling.value = false
  }
}

/* ---------- v1.0.8：耗时分解（瀑布图） ----------
   口径：dns / connect 只在建连时有值；复用连接时 connectMs = 0 且 reusedConnection = true，
   这不代表「连接极快」。代理场景下 connect 不含代理握手，必须标注。 */
interface TimingRow {
  key: string
  label: string
  ms: number
  /** 在总时长里的起始位置百分比 */
  offset: number
  width: number
  color: string
  hint: string
}

const timings = computed(() => result.value?.timings ?? null)

const timingRows = computed<TimingRow[]>(() => {
  const t = timings.value
  if (!t) return []
  const total = Math.max(t.totalMs, 1)
  const rows: TimingRow[] = []
  let cursor = 0
  const push = (key: string, label: string, ms: number, color: string, hint: string) => {
    if (!(ms > 0)) return
    rows.push({
      key,
      label,
      ms,
      offset: (cursor / total) * 100,
      width: Math.max((ms / total) * 100, 0.5),
      color,
      hint,
    })
    cursor += ms
  }
  if (t.dnsMs && t.dnsMs > 0) push('dns', 'DNS 解析', t.dnsMs, 'var(--fm-purple)', '域名解析耗时')
  push(
    'connect',
    t.reusedConnection ? '连接（复用）' : 'TCP + TLS',
    t.connectMs,
    'var(--fm-primary)',
    t.reusedConnection ? '复用了已有连接，未新建握手' : '含 TCP 与 TLS 握手',
  )
  push('ttfb', '等待首字节', t.ttfbMs, 'var(--fm-warning)', '从请求发出到收到响应首字节')
  push('download', '正文下载', t.downloadMs, 'var(--fm-success)', '读取响应体的耗时')
  return rows
})

/** 计时口径说明：把「容易被误读」的地方显式写出来 */
const timingNotes = computed<string[]>(() => {
  const t = timings.value
  if (!t) return []
  const notes: string[] = []
  if (t.reusedConnection) {
    notes.push('本次复用了已有连接，连接耗时记为 0 —— 这表示「没有新建连接」，不是「连接很快」。')
  }
  if (t.proxy) {
    notes.push('经过代理：连接耗时不含代理握手时间，实际网络时间会比这里显示的更长。')
  }
  if (!t.dnsMs) {
    notes.push('未记录到 DNS 阶段：域名已被解析缓存，或请求直连 IP。')
  }
  return notes
})

/* ---------- v1.0.8：二进制响应 ---------- */
const bodyKind = computed(() => result.value?.bodyKind ?? 'text')
const isBinaryBody = computed(
  () => bodyKind.value === 'binary' || bodyKind.value === 'stream',
)
const isImageBody = computed(() => {
  const type = (result.value?.headers?.['content-type'] ?? '').toLowerCase()
  return type.startsWith('image/')
})
const isPdfBody = computed(() => {
  const type = (result.value?.headers?.['content-type'] ?? '').toLowerCase()
  return type.includes('application/pdf')
})

/** 落盘响应的绝对路径：asset: 预览与「打开所在目录」都用它 */
const bodyAbsPath = ref('')
const bodyPreviewError = ref('')

const bodyPreviewSrc = computed(() => {
  const preview = result.value?.previewBase64
  if (preview) {
    const type = (result.value?.headers?.['content-type'] ?? 'image/png').split(';')[0]
    return `data:${type};base64,${preview}`
  }
  if (bodyAbsPath.value) {
    try {
      return convertFileSrc(bodyAbsPath.value)
    } catch {
      return ''
    }
  }
  return ''
})

watch(
  () => result.value?.bodyFile,
  async (relPath) => {
    bodyAbsPath.value = ''
    bodyPreviewError.value = ''
    if (!relPath) return
    try {
      bodyAbsPath.value = await api.responseFilePath(relPath)
    } catch (e) {
      bodyPreviewError.value = String(e)
    }
  },
  { immediate: true },
)

/** 二进制响应「另存为」：有落盘文件就走流式拷贝，没有就用 Base64 写盘 */
async function saveBinaryBody() {
  const current = result.value
  if (!current) return
  if (
    resultSource.value === 'run' &&
    !current.bodyFile &&
    !current.previewBase64 &&
    !current.body
  ) {
    message.warning('运行记录未保存二进制内容，请重新发送后再保存')
    return
  }
  const suggested = guessFileName(current)
  const target = await saveFile({ defaultPath: suggested })
  if (!target) return
  try {
    if (current.bodyFile) {
      const absolute = bodyAbsPath.value || (await api.responseFilePath(current.bodyFile))
      await api.fileCopy(absolute, target)
    } else if (current.previewBase64) {
      await api.fileWriteBinary(target, current.previewBase64)
    } else {
      await api.fileWriteText(target, current.body)
    }
    message.success(`已保存到 ${target}`)
  } catch (e) {
    errorDialog.show({ title: '保存响应失败', error: e, context: { 操作: '另存响应体' } })
  }
}

/** 从 Content-Disposition / URL 猜一个像样的文件名 */function guessFileName(current: HttpResult): string {
  const disposition = current.headers?.['content-disposition'] ?? ''
  const quoted = /filename\*?=(?:UTF-8''|")?([^";]+)/i.exec(disposition)
  if (quoted?.[1]) {
    try {
      return decodeURIComponent(quoted[1].trim())
    } catch {
      return quoted[1].trim()
    }
  }
  const type = (current.headers?.['content-type'] ?? '').toLowerCase()
  const ext = type.includes('pdf')
    ? 'pdf'
    : type.includes('png')
      ? 'png'
      : type.includes('jpeg')
        ? 'jpg'
        : type.includes('gif')
          ? 'gif'
          : type.includes('webp')
            ? 'webp'
            : type.includes('zip')
              ? 'zip'
              : 'bin'
  return `response-${current.status}-${Date.now()}.${ext}`
}

/** 打开响应文件所在目录（复用 storage_open，避免再引一个 opener 插件） */
async function openBodyFolder() {
  if (!bodyAbsPath.value) return
  const sep = bodyAbsPath.value.includes('\\') ? '\\' : '/'
  const dir = bodyAbsPath.value.slice(0, bodyAbsPath.value.lastIndexOf(sep))
  try {
    await api.storageOpen(dir)
  } catch (e) {
    errorDialog.show({ title: '打开目录失败', error: e, context: { 操作: 'storage_open' } })
  }
}

async function copyBodyPath() {
  if (!bodyAbsPath.value) return
  try {
    await copyToClipboard(bodyAbsPath.value)
    message.success('路径已复制')
  } catch {
    message.warning('复制失败，请手动选择路径')
  }
}

const runs = ref<RequestRunSummary[]>([])
/** 运行详情按需加载：列表只带 2KB 预览，展开某条时再取完整参数与响应 */
const runDetails = reactive(new Map<number, RequestRun>())
const runDetailLoading = reactive(new Set<number>())
const runsOpen = ref(true)
const runsLoading = ref(false)
const expandedRunId = ref<number | null>(null)

/* ---------- 运行历史：分页 20 条（整页共用一个滚动，不再单独限高） ---------- */
const RUNS_PAGE_SIZE = 20
const runsPage = ref(1)
const runsPanelEl = ref<HTMLElement | null>(null)

const runsTotalPages = computed(() => Math.max(1, Math.ceil(runs.value.length / RUNS_PAGE_SIZE)))

const pagedRuns = computed(() => {
  const start = (runsPage.value - 1) * RUNS_PAGE_SIZE
  return runs.value.slice(start, start + RUNS_PAGE_SIZE)
})

function setRunsPage(page: number) {
  const next = Math.min(Math.max(1, page), runsTotalPages.value)
  if (next === runsPage.value) return
  runsPage.value = next
  expandedRunId.value = null
  // 翻页后把列表顶部带回视野，避免停在上一页的滚动位置
  nextTick(() => {
    runsPanelEl.value?.scrollIntoView({ block: 'start', behavior: 'smooth' })
  })
}

async function loadRuns() {
  const id = form.value.id
  if (!id) return
  runsLoading.value = true
  try {
    const list = await api.runList(id, 200)
    // 等结果期间已切到别的接口：不要把旧接口的运行记录塞进当前面板
    if (form.value.id !== id) return
    runs.value = list
    runsPage.value = 1
    runDetails.clear()
    runDetailLoading.clear()
    expandedRunId.value = null
  } catch (e) {
    if (form.value.id === id) message.error(String(e))
  } finally {
    if (form.value.id === id) runsLoading.value = false
  }
}

async function ensureRunDetail(id: number): Promise<RequestRun | null> {
  const cached = runDetails.get(id)
  if (cached) return cached
  if (runDetailLoading.has(id)) return null
  runDetailLoading.add(id)
  try {
    const detail = await api.runGet(id)
    runDetails.set(id, detail)
    return detail
  } catch (e) {
    message.error(String(e))
    return null
  } finally {
    runDetailLoading.delete(id)
  }
}

async function toggleRun(run: RequestRunSummary) {
  if (expandedRunId.value === run.id) {
    expandedRunId.value = null
    return
  }
  expandedRunId.value = run.id
  await ensureRunDetail(run.id)
}

function runStatusColor(status: number) {
  if (!status) return 'var(--fm-danger)'
  if (status < 300) return 'var(--fm-success)'
  if (status < 400) return 'var(--fm-warning)'
  return 'var(--fm-danger)'
}

function fmtRunTime(ts: number) {
  return formatDateTime(ts)
}

/** 当前响应由哪条运行记录恢复而来 */
const restoredRun = computed(
  () => runs.value.find((run) => run.id === restoredRunId.value) ?? null,
)

function fmtAgo(ts: number) {
  const diff = Math.max(0, Date.now() - ts)
  if (diff < 60_000) return '刚刚'
  if (diff < 3600_000) return `${Math.floor(diff / 60_000)} 分钟前`
  if (diff < 86400_000) return `${Math.floor(diff / 3600_000)} 小时前`
  return `${Math.floor(diff / 86400_000)} 天前`
}

const runSourceHint = computed(() => {
  const run = restoredRun.value
  const when = run ? ` · ${fmtAgo(run.createdAt)}` : ''
  return run?.responseBodyTruncated
    ? `来自运行记录${when}，记录只保存前 256KB；完整响应请查看该次运行或重新发送`
    : `来自运行记录${when}，耗时分解、重定向等实时信息不包含在历史记录中`
})

function fmtTimeOf(ts: number) {
  return formatDateTime(ts)
}

function runHeaders(id: number) {
  return Object.entries(runDetails.get(id)?.responseHeaders ?? {})
}

function runParams(run: RequestRunSummary) {
  return (runDetails.get(run.id)?.params ?? []).filter((item) => item.enabled)
}

function runRequestHeaders(run: RequestRunSummary) {
  return runDetails.get(run.id)?.headers ?? []
}

function runBodyText(run: RequestRunSummary) {
  return runDetails.get(run.id)?.body || run.requestBodyPreview
}

function runResponseText(run: RequestRunSummary) {
  return runDetails.get(run.id)?.responseBody || run.responseBodyPreview
}

function runHasExtraParams(run: RequestRunSummary) {
  return Boolean(runDetails.get(run.id)?.params?.length || runDetails.get(run.id)?.headers?.length)
}

function prettyRunBody(text: string) {
  try {
    return JSON.stringify(JSON.parse(text), null, 2)
  } catch {
    return text
  }
}

function clearRuns() {
  const id = form.value.id
  if (!id) return
  Modal.confirm({
    title: '清空该接口的运行历史？',
    content: '只删除这个接口的运行记录，不影响接口本身与压测报告。',
    okText: '清空',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.runClear(id)
      runs.value = []
      runDetails.clear()
      runDetailLoading.clear()
      expandedRunId.value = null
      runsPage.value = 1
      // 清空运行记录后，页面上已有的响应仍是实时结果，只去掉“来自运行记录”的来源标识
      if (resultSource.value === 'run') {
        resultSource.value = result.value ? 'live' : 'none'
        restoredRunId.value = null
        saveSnapshot(id)
      }
      message.success('已清空')
    },
  })
}

/* ---------- 响应体另存为 / 响应对比 ---------- */
const diffOpen = ref(false)
const diffBaseRunId = ref<number | null>(null)
const diffCustomText = ref('')
const diffUseCustom = ref(false)

const diffRunOptions = computed(() =>
  runs.value.map((run) => ({
    value: run.id,
    label: `#${run.id} · ${run.responseStatus || 'ERR'} · ${fmtRunTime(run.createdAt)}`,
  })),
)

function responseFileName() {
  const base = (form.value.name || 'response').replace(/[\\/:*?"<>|]/g, '_')
  const ext = prettyBody.value.trim().startsWith('{') || prettyBody.value.trim().startsWith('[') ? 'json' : 'txt'
  return `${base}.${ext}`
}

async function saveResponseBody() {
  if (!result.value) return
  try {
    const path = await saveFile({
      title: '保存响应体',
      defaultPath: responseFileName(),
      filters: [
        { name: 'JSON', extensions: ['json'] },
        { name: '文本', extensions: ['txt'] },
      ],
    })
    if (!path) return
    // 超过 2MB 的文本响应后端已经流式落盘，直接拷文件才能拿到完整内容
    // （编辑器里的 body 只保留前 5MB，截断后另存会丢数据）
    if (result.value.bodyFile) {
      const absolute = bodyAbsPath.value || (await api.responseFilePath(result.value.bodyFile))
      await api.fileCopy(absolute, path)
    } else {
      await api.fileWriteText(path, result.value.body)
    }
    message.success('响应体已保存')
  } catch (e) {
    message.error(String(e))
  }
}

async function openDiff() {
  diffUseCustom.value = runs.value.length === 0
  const first = runs.value[0]?.id ?? null
  diffBaseRunId.value = first
  diffCustomText.value = ''
  diffOpen.value = true
  if (first) await ensureRunDetail(first)
}

watch(diffBaseRunId, (id) => {
  if (!diffUseCustom.value && id) void ensureRunDetail(id)
})

const diffBaseText = computed(() => {
  if (diffUseCustom.value) return diffCustomText.value
  const run = diffBaseRunId.value ? runDetails.get(diffBaseRunId.value) : undefined
  return run ? prettyRunBody(run.responseBody) : ''
})

const diffCurrentText = computed(() => (bodyView.value === 'pretty' ? prettyBody.value : result.value?.body ?? ''))

const diffResult = computed<DiffLine[]>(() => {
  if (!diffOpen.value || !result.value) return []
  return diffLines(diffBaseText.value, diffCurrentText.value)
})

const diffSummary = computed(() => diffStats(diffResult.value))

async function openStress() {
  if (!form.value.url.trim()) {
    message.warning('请先填写 URL')
    return
  }
  const ok = await save(false)
  if (!ok) return
  router.push({
    name: 'stress',
    query: {
      requestId: String(form.value.id ?? requestId.value),
      projectId: projectId.value ? String(projectId.value) : undefined,
      // 带上当前环境，压测页按「路由 envId → 计划 env → 项目激活环境」解析（4.2）
      envId: envId.value ? String(envId.value) : undefined,
    },
  })
}

/** 超过该体量不再做 Pretty：一次 5MB 的 stringify 会明显卡住响应面板 */
const PRETTY_MAX = 512 * 1024

const prettyBody = computed(() => {
  const body = result.value?.body ?? ''
  if (!body || body.length > PRETTY_MAX) return body
  try {
    return JSON.stringify(JSON.parse(body), null, 2)
  } catch {
    return body
  }
})

/** 行数按需缓存，避免模板在每次渲染时 split 整段响应 */
const prettyLineCount = computed(() => {
  const text = prettyBody.value
  if (!text) return 0
  let count = 1
  let index = text.indexOf('\n')
  while (index !== -1) {
    count += 1
    index = text.indexOf('\n', index + 1)
  }
  return count
})

const bodyView = ref<'pretty' | 'raw'>('pretty')

/** 响应是 HTML（WAF 拦截页、调试页很常见），可用沙箱 iframe 直接渲染 */
const isHtmlResponse = computed(() => {
  const current = result.value
  if (!current || isBinaryBody.value || current.bodyOmitted || !current.body) return false
  const type = headerOf(current.headers, 'content-type').toLowerCase()
  if (type.includes('text/html') || type.includes('application/xhtml')) return true
  // 不少服务端漏配 content-type，按开头标签兜底识别
  const head = current.body.slice(0, 512).trimStart()
  return /^<!doctype\s+html/i.test(head) || /^<html[\s>]/i.test(head)
})

/** 预览上限：再大就只给源码，整页排版没必要在响应面板里硬扛 */
const HTML_PREVIEW_MAX = 2 * 1024 * 1024
const htmlPreviewable = computed(
  () => isHtmlResponse.value && (result.value?.body.length ?? 0) <= HTML_PREVIEW_MAX,
)

/** 预览是临时视图，不写进 bodyView：现场快照的类型仍只认 pretty / raw */
const htmlPreview = ref(false)
const htmlPreviewActive = computed(() => htmlPreview.value && htmlPreviewable.value)

/** 工具栏视图：HTML 用「源码 / 预览」两段（非 JSON 的 Pretty 与 Raw 内容相同），其余仍是 Pretty / Raw */
const responseView = computed<'pretty' | 'raw' | 'html'>({
  get: () => {
    if (htmlPreviewActive.value) return 'html'
    return htmlPreviewable.value ? 'raw' : bodyView.value
  },
  set: (value) => {
    htmlPreview.value = value === 'html'
    // HTML 的「源码」只是临时视图，不覆盖 Pretty/Raw 偏好，免得影响后续 JSON 响应
    if (value !== 'html' && !htmlPreviewable.value) bodyView.value = value
  },
})

/** Body 页签角标：预览态不展示源码行数，改显示响应体大小 */
const bodyTabBadge = computed(() => {
  const current = result.value
  if (!current) return '0'
  if (htmlPreviewActive.value) return fmtSize(current.sizeBytes)
  if (isBinaryBody.value) return fmtSize(current.bodyBytes || current.sizeBytes)
  return prettyLineCount.value ? `${prettyLineCount.value} 行` : '0'
})

const responseBodyText = computed(() =>
  bodyView.value === 'pretty' ? prettyBody.value : result.value?.body ?? '',
)

/** 响应正文只有以 { / [ 开头才按 JSON 着色，其余保持纯文本 */
const responseLanguage = computed<'json' | 'plain'>(() => {
  const text = responseBodyText.value.trimStart()
  return text.startsWith('{') || text.startsWith('[') ? 'json' : 'plain'
})

function openResponseSearch() {
  if (!result.value || isBinaryBody.value) return
  // 预览是 iframe，搜索作用于源码：先退出预览
  htmlPreview.value = false
  if (responseTab.value !== 'body') responseTab.value = 'body'
  nextTick(() => responseBodyRef.value?.openSearch())
}

/** Response 面板聚焦时 Ctrl/Cmd+F 打开搜索；输入框内保留原有查找行为 */
function onGlobalKeydown(e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return
  if (e.key !== 'f' && e.key !== 'F') return
  if (!result.value || isBinaryBody.value) return
  const active = document.activeElement as HTMLElement | null
  const tag = active?.tagName
  if (tag === 'INPUT' || tag === 'TEXTAREA' || active?.isContentEditable) return
  e.preventDefault()
  openResponseSearch()
}

// 新响应或切换 Pretty/Raw 后正文滚回顶部，避免停在上一次的滚动位置
watch([result, bodyView], () => {
  nextTick(() => responseBodyRef.value?.scrollToTop())
})

/* 字节数防抖：大 Body 每次按键都 new Blob 也是一笔可见开销 */
const bodySize = ref(0)
let bodySizeTimer: number | undefined

watch(
  () => form.value.body,
  (body) => {
    if (bodySizeTimer) window.clearTimeout(bodySizeTimer)
    bodySizeTimer = window.setTimeout(() => {
      bodySizeTimer = undefined
      bodySize.value = new Blob([body ?? '']).size
    }, 300)
  },
  { immediate: true },
)

/** 体积档位：ok / warn（建议值内偏大）/ blocked（超过硬上限，禁止发送） */
const bodyLevel = computed(() => bodySizeLevel(bodySize.value))

/** 文件类 Body 的说明：不受正文上限约束，但单个文件有 2GB 上限（文件要整份读进内存） */
const uploadFileHint = `文件由本机直接读取，不受请求体体积上限限制，单个文件最大 ${UPLOAD_FILE_MAX_BYTES / 1024 / 1024 / 1024} GB`

/** 文件类型（Binary / Form-Data）的正文只存路径，文件由后端直接读取，不受体积上限约束 */
const bodySizeApplies = computed(() => !isFileBackedBodyType(form.value.bodyType))

const projectName = computed(
  () => store.projects.find((p) => p.id === projectId.value)?.name ?? '',
)

/** 超过该字符数时格式化前先确认：大文本解析和回填会占用几百毫秒 */
const FORMAT_CONFIRM_MAX = 2 * 1024 * 1024
/** 实时 JSON 体检的最大长度：超大正文不逐键扫描，避免输入卡顿（仍可手动格式化） */
const BODY_LIVE_JSON_MAX = 512 * 1024

const bodyAreaRef = ref<InstanceType<typeof CodeArea> | null>(null)
const formattingBody = ref(false)
type BodyJsonStatus =
  | { kind: 'empty' }
  | { kind: 'unknown' }
  | { kind: 'valid' }
  | { kind: 'loose'; repairs: LooseRepair[] }
  | { kind: 'invalid'; message: string; line: number | null; column: number | null }
const jsonStatus = ref<BodyJsonStatus>({ kind: 'empty' })
const jsonErrorLine = ref(0)
let jsonCheckTimer: number | undefined

const jsonStatusLabel = computed(() => {
  const status = jsonStatus.value
  if (status.kind === 'valid') return 'JSON 合法'
  if (status.kind === 'loose') return '可自动修复'
  if (status.kind === 'invalid') return '语法错误'
  return ''
})

const jsonRepairText = computed(() => {
  if (jsonStatus.value.kind !== 'loose') return ''
  const looseFixes = jsonStatus.value.repairs.filter((item) => item !== 'bigNumber')
  return describeLooseRepairs(looseFixes.length ? looseFixes : jsonStatus.value.repairs)
})

function invalidJsonStatus(rawMessage: string): BodyJsonStatus {
  const text = rawMessage.trim() || 'JSON 格式不正确'
  const location = extractJsonErrorLocation(text)
  jsonErrorLine.value = location?.line ?? 0
  return {
    kind: 'invalid',
    message: text,
    line: location?.line ?? null,
    column: location?.column ?? null,
  }
}

function checkBodyJsonNow() {
  if (jsonCheckTimer) {
    window.clearTimeout(jsonCheckTimer)
    jsonCheckTimer = undefined
  }
  if (form.value.bodyType !== 'json') {
    jsonStatus.value = { kind: 'empty' }
    jsonErrorLine.value = 0
    return
  }
  const text = form.value.body ?? ''
  if (!text.trim()) {
    jsonStatus.value = { kind: 'empty' }
    jsonErrorLine.value = 0
    return
  }
  if (text.length > BODY_LIVE_JSON_MAX) {
    jsonStatus.value = { kind: 'unknown' }
    jsonErrorLine.value = 0
    return
  }
  const issue = checkJsonTemplate(text)
  if (!issue) {
    jsonStatus.value = { kind: 'valid' }
    jsonErrorLine.value = 0
    return
  }
  if (issue.kind === 'loose') {
    jsonStatus.value = { kind: 'loose', repairs: issue.repairs }
    jsonErrorLine.value = 0
    return
  }
  jsonStatus.value = invalidJsonStatus(issue.message)
}

watch(
  [() => form.value.body, () => form.value.bodyType],
  () => {
    if (form.value.bodyType !== 'json') {
      checkBodyJsonNow()
      return
    }
    if (jsonCheckTimer) window.clearTimeout(jsonCheckTimer)
    jsonCheckTimer = window.setTimeout(() => {
      jsonCheckTimer = undefined
      checkBodyJsonNow()
    }, 350)
  },
  { immediate: true },
)

function locateBodyError() {
  const status = jsonStatus.value
  if (status.kind !== 'invalid') return
  if (status.line) bodyAreaRef.value?.gotoLine(status.line, status.column ?? 1)
  else bodyAreaRef.value?.focus()
}

/** 格式化结果的提示：既要说清改了什么（会改变发送字节），也要单独提醒大整数 */
function notifyJsonFormatResult(result: { repairs: LooseRepair[] }) {
  const fixed = result.repairs.filter((item) => item !== 'bigNumber')
  if (result.repairs.includes('bigNumber')) {
    message.warning(
      '正文里有超出安全范围的整数，已原样保留数字写法；若服务端按 JS 数字解析仍可能丢精度，需要绝对安全请写成字符串',
      6,
    )
  }
  if (fixed.length) {
    // 宽松模式会改写正文字节（单引号→双引号、全角→半角、去尾逗号等），必须让用户知道
    message.warning(
      `已按宽松模式格式化：修正了${describeLooseRepairs(fixed)}，发送时将使用规范化后的 JSON`,
      5,
    )
    return
  }
  if (!result.repairs.length) message.success('已格式化')
}

/** Raw 正文：先按 JSON 试，再按 XML 试，都不是就明确说清支持范围 */
async function formatRawBody(text: string) {
  const issue = checkJsonTemplate(text)
  if (!issue || issue.kind === 'loose') {
    const result = await formatJsonTemplateLooseAsync(text)
    form.value.body = result.text
    notifyJsonFormatResult(result)
    return
  }
  if (/^[\[{]/.test(text.trimStart())) {
    message.error(`JSON 解析失败：${issue.message}`)
    return
  }
  if (looksLikeXml(text)) {
    try {
      form.value.body = formatXml(text)
      message.success('已格式化为 XML')
    } catch (error) {
      message.error(error instanceof Error ? error.message : 'XML 解析失败')
    }
    return
  }
  message.warning('Raw 目前支持 JSON 与 XML 格式化，当前内容未识别为这两种格式')
}

async function formatBody() {
  const text = form.value.body
  if (!text.trim() || formattingBody.value) return
  if (text.length > FORMAT_CONFIRM_MAX) {
    const confirmed = await new Promise<boolean>((resolve) => {
      Modal.confirm({
        title: 'Body 较大，格式化可能停顿片刻',
        content: `当前 ${fmtSize(new Blob([text]).size)}，格式化会重新排版整段内容，是否继续？`,
        okText: '开始格式化',
        cancelText: '取消',
        onOk: () => resolve(true),
        onCancel: () => resolve(false),
      })
    })
    if (!confirmed) return
  }
  const isRaw = form.value.bodyType === 'raw'
  formattingBody.value = true
  const hide = message.loading(isRaw ? '正在识别内容…' : '正在格式化…', 0)
  try {
    if (isRaw) {
      await formatRawBody(text)
      return
    }
    const result = await formatJsonTemplateLooseAsync(text)
    form.value.body = result.text
    checkBodyJsonNow()
    notifyJsonFormatResult(result)
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error)
    if (isRaw) {
      message.error(`格式化失败：${detail}`)
    } else {
      message.error(`JSON 解析失败：${detail}`)
      jsonStatus.value = invalidJsonStatus(detail)
    }
  } finally {
    formattingBody.value = false
    hide()
  }
}

/* ---------- Body 批量替换 ---------- */
const replaceOpen = ref(false)
const replaceFind = ref('')
const replaceWith = ref('')
const replaceCase = ref(false)
const replaceCount = ref(0)
let replaceTimer: number | undefined

// 匹配数按 150ms 防抖统计，几 MB 的 Body 也不会每敲一个字就全量扫描
watch(
  [replaceFind, replaceCase, () => form.value.body],
  () => {
    if (replaceTimer) window.clearTimeout(replaceTimer)
    replaceTimer = window.setTimeout(() => {
      replaceTimer = undefined
      replaceCount.value = replaceFind.value
        ? findMatches(form.value.body, replaceFind.value, replaceCase.value).length
        : 0
    }, 150)
  },
  { immediate: true },
)

// 切到不支持的 Body 类型时收起替换条，避免误操作
watch(
  () => form.value.bodyType,
  (type) => {
    if (type !== 'json' && type !== 'raw') replaceOpen.value = false
  },
)

function applyReplaceAll() {
  if (!replaceFind.value) return
  const { text, count } = replaceAllLiteral(
    form.value.body,
    replaceFind.value,
    replaceWith.value,
    replaceCase.value,
  )
  if (!count) {
    message.info('没有找到要替换的内容')
    return
  }
  form.value.body = text
  message.success(`已替换 ${count} 处`)
}

async function copyBody() {
  const text = result.value?.body ?? ''
  if (!text) return
  try {
    await copyToClipboard(text)
    message.success('已复制响应体')
  } catch {
    message.error('复制失败')
  }
}

/* ---------- 实际请求：发送前把「变量替换 + Query 拼接 + 认证头」算一遍 ---------- */
const sentPreview = computed(() => {
  const env = store.environments.find((item) => item.id === envId.value)
  return previewRequest(form.value, env?.variables)
})
const sentHeaderQuery = ref('')
const filteredSentHeaders = computed(() => {
  const keyword = sentHeaderQuery.value.trim().toLowerCase()
  if (!keyword) return sentPreview.value.headers
  return sentPreview.value.headers.filter(
    (item) =>
      item.key.toLowerCase().includes(keyword) || item.value.toLowerCase().includes(keyword),
  )
})
const HEADER_SOURCE_TEXT: Record<string, string> = {
  user: '手填',
  auth: '认证注入',
  auto: '自动补',
}

function copySentUrl() {
  const url = sentPreview.value.url
  if (!url) {
    message.warning('还没有填写 URL')
    return
  }
  copyToClipboard(url)
    .then(() => message.success('已复制最终地址'))
    .catch(() => message.error('复制失败'))
}

function copySentHeaders() {
  const list = filteredSentHeaders.value
  if (!list.length) {
    message.warning('没有可复制的请求头')
    return
  }
  const text = list.map((item) => `${item.key}: ${item.value}`).join('\n')
  copyToClipboard(text)
    .then(() => message.success(`已复制 ${list.length} 条请求头`))
    .catch(() => message.error('复制失败'))
}

/* ---------- 代码片段（Postman 风格） ---------- */
const codeOpen = ref(false)
const snippetKey = ref('curl')
const snippets = computed<Snippet[]>(() => {
  const env = store.environments.find((item) => item.id === envId.value)
  return buildSnippets(form.value, env?.variables)
})
const activeSnippet = computed(
  () => snippets.value.find((item) => item.key === snippetKey.value) ?? snippets.value[0],
)

/* 生成内容默认只读；进入编辑后改动按代码类型分别留存，复制取改动后的文本 */
const codeEditing = ref(false)
const codeEditText = ref('')
const codeAreaRef = ref<HTMLTextAreaElement | null>(null)
const editedCodes = reactive<Record<string, string>>({})

const activeCode = computed(
  () => editedCodes[snippetKey.value] ?? activeSnippet.value.code,
)
const isCodeEdited = computed(() => editedCodes[snippetKey.value] !== undefined)

function startEditCode() {
  codeEditText.value = activeCode.value
  codeEditing.value = true
  nextTick(() => {
    fitCodeArea()
    codeAreaRef.value?.focus()
  })
}

function fitCodeArea() {
  const el = codeAreaRef.value
  if (!el) return
  const max = Math.max(260, window.innerHeight - 300)
  el.style.height = 'auto'
  el.style.height = `${Math.min(Math.max(el.scrollHeight + 2, 240), max)}px`
}

function finishEditCode() {
  // 与生成内容一致时不留残余草稿，避免误报「已修改」
  if (codeEditText.value === activeSnippet.value.code) {
    delete editedCodes[snippetKey.value]
  } else {
    editedCodes[snippetKey.value] = codeEditText.value
  }
  codeEditing.value = false
}

function resetCode() {
  delete editedCodes[snippetKey.value]
  codeEditText.value = activeSnippet.value.code
}

watch(codeEditText, (text) => {
  if (!codeEditing.value) return
  if (text === activeSnippet.value.code) delete editedCodes[snippetKey.value]
  else editedCodes[snippetKey.value] = text
  nextTick(fitCodeArea)
})

/* 编辑中切换语言：先落盘当前草稿，再载入目标语言的文本 */
watch(snippetKey, () => {
  codeEditText.value = activeCode.value
  if (codeEditing.value) nextTick(fitCodeArea)
})

/* 关闭抽屉时退出编辑态，下次打开仍是默认的只读视图（草稿保留） */
watch(codeOpen, (open) => {
  if (!open) codeEditing.value = false
})

function openCode() {
  if (!form.value.url?.trim()) {
    message.warning('请先填写请求 URL')
    return
  }
  codeOpen.value = true
}

async function copySnippet() {
  try {
    await copyToClipboard(activeCode.value)
    message.success(
      isCodeEdited.value
        ? `已复制修改后的 ${activeSnippet.value.label} 代码`
        : `已复制 ${activeSnippet.value.label} 代码`,
    )
  } catch {
    message.error('复制失败')
  }
}

function fmtSize(n: number) {
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`
  return `${(n / 1024 / 1024).toFixed(2)} MB`
}

const responseHeaders = computed(() => {
  if (!result.value) return []
  return Object.entries(result.value.headers).map(([key, value]) => ({ key, value }))
})

const responseHeaderQuery = ref('')
const filteredResponseHeaders = computed(() => {
  const keyword = responseHeaderQuery.value.trim().toLowerCase()
  if (!keyword) return responseHeaders.value
  return responseHeaders.value.filter(
    (item) =>
      item.key.toLowerCase().includes(keyword) || item.value.toLowerCase().includes(keyword),
  )
})

function copyResponseHeaders() {
  const list = filteredResponseHeaders.value
  if (!list.length) {
    message.warning('没有可复制的响应头')
    return
  }
  copyToClipboard(list.map((item) => `${item.key}: ${item.value}`).join('\n'))
    .then(() => message.success(`已复制 ${list.length} 条响应头`))
    .catch(() => message.error('复制失败'))
}
</script>

<template>
  <div class="editor-root">
    <a-spin :spinning="loading">
    <div class="editor-page">
      <aside class="api-side" :class="{ collapsed: !apiSideOpen }">
        <div class="side-head">
          <template v-if="apiSideOpen">
            <span class="side-title">接口</span>
            <span class="side-total">{{ quickOptions.length }}</span>
          </template>
          <div class="side-head-actions">
            <a-dropdown v-if="apiSideOpen" :trigger="['click']" placement="bottomLeft">
              <button type="button" class="side-action" title="新建接口 / 集合" aria-label="新建接口或集合">
                <PlusOutlined />
              </button>
              <template #overlay>
                <a-menu @click="onSideCreateMenu">
                  <a-menu-item key="request">新建接口</a-menu-item>
                  <a-menu-item key="collection">新建集合</a-menu-item>
                  <a-menu-item key="curl">从 cURL 导入</a-menu-item>
                </a-menu>
              </template>
            </a-dropdown>
            <a-dropdown v-if="apiSideOpen" :trigger="['click']" placement="bottomLeft" :disabled="sideImporting">
              <button
                type="button"
                class="side-action"
                :disabled="sideImporting"
                title="导入接口文件"
                aria-label="导入接口文件"
              >
                <ImportOutlined />
              </button>
              <template #overlay>
                <a-menu @click="onSideImportMenu">
                  <a-menu-item key="file">Postman / Apifox / HAR 文件</a-menu-item>
                  <a-menu-item key="openapi">OpenAPI / Swagger 文件</a-menu-item>
                  <a-menu-item key="bruno">Bruno 目录</a-menu-item>
                  <a-menu-item key="curl">cURL 命令</a-menu-item>
                </a-menu>
              </template>
            </a-dropdown>
            <a-tooltip :title="apiSideOpen ? '收起接口列表' : '展开接口列表'" placement="right">
              <button type="button" class="side-toggle" @click="toggleApiSide">
                <MenuUnfoldOutlined v-if="!apiSideOpen" />
                <MenuFoldOutlined v-else />
              </button>
            </a-tooltip>
          </div>
        </div>
        <template v-if="apiSideOpen">
          <div class="side-search">
            <a-input
              v-model:value="apiSideQuery"
              size="small"
              allow-clear
              placeholder="搜索接口 / 集合"
              class="side-search-input"
            >
              <template #prefix><SearchOutlined /></template>
            </a-input>
          </div>
          <div class="side-tree">
            <div v-if="!sideRows.length" class="side-empty">
              <div>{{ apiSideQuery.trim() ? '没有匹配的接口' : '当前项目还没有接口' }}</div>
              <button
                v-if="apiSideQuery.trim()"
                type="button"
                class="side-empty-link"
                @click="apiSideQuery = ''"
              >
                清空搜索
              </button>
              <button v-else type="button" class="side-empty-link" @click="openCreateRequest()">
                新建接口
              </button>
            </div>
            <template v-for="row in sideRows" :key="row.key">
              <div
                v-if="row.kind === 'collection'"
                class="side-col"
                :style="{ paddingLeft: `${6 + row.depth * 12}px` }"
                @click="toggleSideCollection(row.id)"
              >
                <DownOutlined class="side-caret" :class="{ closed: !row.expanded }" />
                <FolderOpenOutlined v-if="row.expanded" class="side-folder" />
                <FolderOutlined v-else class="side-folder" />
                <span class="side-col-name" :title="row.name">{{ row.name }}</span>
                <span v-if="row.count" class="side-count">{{ row.count }}</span>
                <button
                  type="button"
                  class="side-col-plus"
                  :title="`在「${row.name}」中新建接口`"
                  :aria-label="`在 ${row.name} 中新建接口`"
                  @click.stop="openCreateRequest(row.id)"
                >
                  <PlusOutlined />
                </button>
                <span class="side-more-wrap" @click.stop>
                  <a-dropdown :trigger="['click']" placement="bottomRight">
                    <button
                      type="button"
                      class="side-col-more"
                      :title="`「${row.name}」更多操作`"
                      :aria-label="`${row.name} 更多操作`"
                    >
                      <MoreOutlined />
                    </button>
                    <template #overlay>
                      <a-menu @click="(e: any) => onSideCollectionMenu(e.key, row.id)">
                        <a-menu-item key="child">新建子集合</a-menu-item>
                        <a-menu-item key="rename">重命名</a-menu-item>
                        <a-menu-item key="delete" danger>删除集合</a-menu-item>
                      </a-menu>
                    </template>
                  </a-dropdown>
                </span>
              </div>
              <div
                v-else
                class="side-req"
                :class="{ active: row.id === requestId }"
                :style="{ paddingLeft: `${12 + row.depth * 12}px` }"
                :title="`${row.method} ${row.name}`"
                @click="sideOpenRequest(row.id)"
              >
                <span class="side-method" :class="`m-${row.method}`">{{ row.method }}</span>
                <span class="side-req-name">{{ row.name }}</span>
                <span class="side-more-wrap" @click.stop>
                  <a-dropdown :trigger="['click']" placement="bottomRight">
                    <button
                      type="button"
                      class="side-col-more"
                      :title="`「${row.name}」更多操作`"
                      :aria-label="`${row.name} 更多操作`"
                    >
                      <MoreOutlined />
                    </button>
                    <template #overlay>
                      <a-menu @click="(e: any) => onSideRequestMenu(e.key, row.id)">
                        <a-menu-item key="delete" danger>删除接口</a-menu-item>
                      </a-menu>
                    </template>
                  </a-dropdown>
                </span>
              </div>
            </template>
          </div>
        </template>
      </aside>
      <div class="editor-main">
      <ProjectToolbar
        :project-id="projectId"
        :collection-count="sideCollectionCount"
        :request-count="quickOptions.length"
        :environment-id="envId"
        @changed="onProjectToolbarChanged"
        @import-curl="openSideCurl"
      />
      <template v-if="requestId">
      <div class="topbar">
        <div class="left">
          <span class="crumb">
            <a-input
              v-model:value="form.name"
              class="name-input"
              placeholder="请求名称"
              :title="form.name"
            />
          </span>
          <span class="saved-hint" :class="`is-${autoState}`">
            <template v-if="autoState === 'saving'">保存中…</template>
            <template v-else-if="autoState === 'dirty'">待自动保存</template>
            <template v-else-if="autoState === 'error'">保存失败</template>
            <template v-else>已自动保存</template>
            <template v-if="form.id"> · #{{ form.id }}</template>
          </span>
        </div>
        <div class="right">
          <a-tooltip :title="form.id ? '请求历史' : '先保存接口后才能查看历史'">
            <span class="icon-wrap">
              <a-button
                class="icon-btn"
                :disabled="!form.id"
                @click="historyOpen = true"
              >
                <template #icon><HistoryOutlined /></template>
              </a-button>
            </span>
          </a-tooltip>
          <a-tooltip :title="form.id ? '接口文档' : '先保存接口后才能生成文档'">
            <span class="icon-wrap">
              <a-button class="icon-btn" :disabled="!form.id" @click="docsOpen = true">
                <template #icon><FileTextOutlined /></template>
              </a-button>
            </span>
          </a-tooltip>
          <a-tooltip title="生成调用代码">
            <a-button class="icon-btn" @click="openCode">
              <template #icon><CodeOutlined /></template>
            </a-button>
          </a-tooltip>
          <a-tooltip title="Cookie 管理">
            <a-button class="icon-btn" @click="openCookies">
              <template #icon><KeyOutlined /></template>
            </a-button>
          </a-tooltip>

          <a-dropdown :trigger="['click']" placement="bottomRight">
            <a-tooltip title="AI 分析">
              <a-button class="icon-btn">
                <template #icon><AiSparkIcon /></template>
              </a-button>
            </a-tooltip>
            <template #overlay>
              <a-menu @click="(info: any) => onAiMenu(String(info.key))">
                <a-menu-item key="explain">解释这次请求 / 响应</a-menu-item>
                <a-menu-item key="assert">生成断言脚本</a-menu-item>
                <a-menu-item key="post">生成后置提取脚本</a-menu-item>
                <a-menu-item key="optimize">优化这个接口定义</a-menu-item>
                <a-menu-divider />
                <a-menu-item key="handoff">带这次请求去航仔</a-menu-item>
              </a-menu>
            </template>
          </a-dropdown>

          <a-popover trigger="click" placement="bottomRight" :overlay-style="{ width: '340px' }">
            <template #content>
              <div class="send-opt-panel">
                <div class="send-opt-title">发送选项</div>
                <div class="send-opt-row">
                  <span class="send-opt-label">协议</span>
                  <a-radio-group v-model:value="protocol" size="small">
                    <a-radio-button value="auto">自动</a-radio-button>
                    <a-radio-button value="http1">HTTP/1.1</a-radio-button>
                    <a-radio-button value="http2">HTTP/2</a-radio-button>
                  </a-radio-group>
                </div>
                <div class="send-opt-hint">
                  自动按 ALPN 协商；选 HTTP/2 时明文 <code>http://</code> 会被拒绝（h2c 需要预置知识，暂不支持）。
                </div>
                <div class="send-opt-row">
                  <span class="send-opt-label">重定向</span>
                  <a-checkbox v-model:checked="followRedirects">
                    跟随（最多 10 跳）
                  </a-checkbox>
                </div>
                <div class="send-opt-row">
                  <span class="send-opt-label">失败重试</span>
                  <a-checkbox v-model:checked="retryEnabled">启用</a-checkbox>
                </div>
                <template v-if="retryEnabled">
                  <div class="send-opt-row">
                    <span class="send-opt-label">最多尝试</span>
                    <a-input-number
                      v-model:value="retryMaxAttempts"
                      :min="1"
                      :max="4"
                      size="small"
                      style="width: 90px"
                    />
                    <span class="send-opt-hint inline">次（含首次）</span>
                  </div>
                  <div class="send-opt-row">
                    <a-checkbox v-model:checked="retryAllowNonIdempotent">
                      允许对非幂等方法重试
                    </a-checkbox>
                  </div>
                  <div v-if="retryNeedsConfirm && !retryAllowNonIdempotent" class="send-opt-warn">
                    {{ form.method.toUpperCase() }} 不是幂等方法，未勾选时不会重试（避免重复下单/重复扣款）。
                  </div>
                  <div class="send-opt-hint">
                    仅对 408 / 429 / 5xx 重试，退避 200 → 400 → 800 ms，服务端给 <code>Retry-After</code> 时按它等待（上限 10s）。
                  </div>
                </template>
              </div>
            </template>
            <a-tooltip
              :title="
                protocol !== 'auto' || !followRedirects || retryEnabled
                  ? '发送选项（当前有非默认项）'
                  : '发送选项'
              "
            >
              <a-button
                class="icon-btn"
                :class="{ 'has-badge': protocol !== 'auto' || !followRedirects || retryEnabled }"
              >
                <template #icon><SettingOutlined /></template>
              </a-button>
            </a-tooltip>
          </a-popover>

          <a-tooltip
            :title="insecure ? '已关闭证书校验，正在忽略 TLS 错误' : '忽略证书校验'"
          >
            <a-button
              class="icon-btn cert-btn"
              :class="{ danger: insecure }"
              :aria-pressed="insecure"
              @click="insecure = !insecure"
            >
              <template #icon><SafetyCertificateOutlined /></template>
            </a-button>
          </a-tooltip>

          <a-tooltip v-if="form.id" title="删除这个请求">
            <a-button class="icon-btn del-btn" danger @click="deleteRequest">
              <template #icon><DeleteOutlined /></template>
            </a-button>
          </a-tooltip>

          <span class="topbar-sep" />

          <a-button class="stress-btn" @click="openStress">
            <template #icon><ThunderboltOutlined /></template>
            压测
          </a-button>
          <a-button :loading="saving" @click="save()">
            <template #icon><SaveOutlined /></template>
            保存
          </a-button>
        </div>
      </div>

      <div class="tabs-bar">
        <div ref="tabsScrollEl" class="tabs-scroll">
          <div
            v-for="tab in tabStore.tabs"
            :key="tab.id"
            class="req-tab"
            :class="{ active: tab.id === requestId }"
            :title="tab.name"
            @click="switchTab(tab.id)"
            @auxclick.middle.prevent="closeTab(tab.id)"
          >
            <span class="tab-method" :class="`m-${tab.method}`">{{ tab.method }}</span>
            <span class="tab-name">{{ tab.name || '未命名请求' }}</span>
            <span class="tab-close" @click.stop="closeTab(tab.id)">
              <CloseOutlined />
            </span>
          </div>
        </div>
        <div class="tabs-tools">
          <span class="tabs-count">{{ tabStore.tabs.length }} / {{ MAX_REQUEST_TABS }}</span>
          <a-button v-if="tabStore.tabs.length > 1" type="text" size="small" @click="closeAllTabs">
            关闭全部
          </a-button>
        </div>
      </div>

      <div class="url-bar">
        <div class="request-bar">
          <a-select v-model:value="form.protocol" class="proto-select" :bordered="false">
            <a-select-option v-for="item in REQUEST_PROTOCOLS" :key="item.value" :value="item.value">
              {{ item.label }}
            </a-select-option>
          </a-select>
          <span class="bar-sep" />
          <a-select v-model:value="form.method" class="method-select" :class="`m-${form.method}`" :bordered="false">
            <a-select-option v-for="m in methods" :key="m" :value="m">{{ m }}</a-select-option>
          </a-select>
          <span class="bar-sep" />
          <a-input
            v-model:value="form.url"
            class="url-input mono"
            :bordered="false"
            :placeholder="
              requestProtocol === 'websocket'
                ? 'ws://localhost:8080/socket'
                : requestProtocol === 'sse'
                  ? 'https://api.example.com/events（SSE 流地址）'
                  : 'https://api.example.com/users 或 {{base_url}}/users'
            "
            @press-enter="isRealtime ? connectRealtime() : send()"
          />
          <span class="bar-sep soft" />
          <a-select
            v-model:value="envId"
            class="env-select"
            :bordered="false"
            placeholder="不使用环境"
            allow-clear
          >
            <a-select-option v-for="env in store.environments" :key="env.id" :value="env.id">
              {{ env.name }}
            </a-select-option>
          </a-select>
          <a-tooltip :title="projectId ? '管理环境变量（增删变量、环境脚本）' : '当前接口未关联项目，无法管理环境'">
            <a-button
              type="text"
              size="small"
              class="env-gear"
              :disabled="!projectId"
              @click="envDrawerOpen = true"
            >
              <template #icon><SettingOutlined /></template>
            </a-button>
          </a-tooltip>
          <a-button
            type="primary"
            class="send-btn"
            :loading="isRealtime ? rtBusy : sending"
            @click="onSendClick"
          >
            <template #icon><SendOutlined /></template>
            {{ isRealtime ? (rtConnected ? '重连' : '连接') : '发送' }}
          </a-button>
          <a-tooltip v-if="isRealtime && rtConnected" title="断开当前实时连接">
            <a-button danger class="stop-btn" @click="closeRealtime()">断开</a-button>
          </a-tooltip>
          <a-tooltip
            v-else-if="sending && !isRealtime"
            title="停止本次请求（连接、等待或下载阶段都可以中断）"
          >
            <a-button danger class="stop-btn" :loading="cancelling" @click="cancelSend">
              停止
            </a-button>
          </a-tooltip>
        </div>
        <div class="url-tip">
          <a-popover trigger="click" placement="bottomRight">
            <template #content>
              <div class="faker-panel">
                <a-tag
                  v-for="item in FAKER_SAMPLES"
                  :key="item.expr"
                  class="faker-tag"
                  @click="copyFaker(item.expr)"
                >
                  {{ item.label }}
                </a-tag>
                <div class="faker-hint">点击复制表达式，粘贴到 URL / Header / Body；发送时生成随机值</div>
              </div>
            </template>
            <a class="faker-entry">faker 变量</a>
          </a-popover>
          <span v-if="fakerCount" class="faker-count">· 将生成 {{ fakerCount }} 个随机值</span>
          <span class="url-hint">Enter 发送 · 支持环境变量</span>
        </div>
      </div>

      <div class="panes">
        <PaneDivider storage-key="astroman:request:split" />
        <div class="req-pane fm-card">
          <div class="pane-head">
            <span class="pane-title">
              <span class="pane-dot req" />
              请求
            </span>
            <span class="pane-meta mono">
              {{ form.method }} · {{ enabledParams }} Params · {{ enabledHeaders }} Headers
            </span>
          </div>
          <a-tabs v-model:active-key="activeTab" size="small" class="tabs">
            <a-tab-pane key="params">
              <template #tab>
                Params <span class="tab-count">{{ enabledParams }}</span>
              </template>
              <div class="tab-body">
                <KeyValueEditor v-model="form.params" key-placeholder="参数名" value-placeholder="参数值" />
              </div>
            </a-tab-pane>
            <a-tab-pane key="headers">
              <template #tab>
                Headers <span class="tab-count">{{ enabledHeaders }}</span>
              </template>
              <div class="tab-body">
                <div class="header-tools">
                  <a-select
                    class="preset-select"
                    size="small"
                    placeholder="插入常用请求头"
                    :value="undefined"
                    @change="(v: number) => applyHeaderPreset(v)"
                  >
                    <a-select-opt-group
                      v-for="group in headerGroups"
                      :key="group.label"
                      :label="group.label"
                    >
                      <a-select-option
                        v-for="preset in group.items"
                        :key="preset.id"
                        :value="preset.id"
                      >
                        {{ preset.key }}: {{ preset.value }}
                      </a-select-option>
                    </a-select-opt-group>
                  </a-select>
                  <span class="header-hint">选择后自动追加，已存在的同名头会覆盖值</span>
                </div>
                <KeyValueEditor v-model="form.headers" key-placeholder="Header 名" value-placeholder="Header 值" />
              </div>
            </a-tab-pane>
            <a-tab-pane key="auth">
              <template #tab>
                Auth <span v-if="authActive" class="tab-count">{{ authKind }}</span>
              </template>
              <div class="tab-body auth-tab">
                <a-radio-group v-model:value="authKind" size="small" button-style="solid">
                  <a-radio-button v-for="item in authKinds" :key="item.value" :value="item.value">
                    {{ item.label }}
                  </a-radio-button>
                </a-radio-group>

                <div v-if="authKind === 'bearer'" class="auth-form">
                  <a-input-password
                    v-model:value="form.auth!.token"
                    placeholder="Token，支持环境变量引用"
                    allow-clear
                  />
                  <span class="header-hint">发送时自动添加请求头 Authorization: Bearer &lt;token&gt;</span>
                </div>

                <div v-else-if="authKind === 'basic'" class="auth-form">
                  <a-input v-model:value="form.auth!.username" placeholder="用户名" allow-clear />
                  <a-input-password v-model:value="form.auth!.password" placeholder="密码" allow-clear />
                  <span class="header-hint">发送时自动生成 Basic 认证头（用户名:密码 的 Base64）</span>
                </div>

                <div v-else-if="authKind === 'apikey'" class="auth-form">
                  <a-input v-model:value="form.auth!.key" placeholder="Key（如 X-API-Key）" allow-clear />
                  <a-input-password v-model:value="form.auth!.value" placeholder="Value" allow-clear />
                  <a-radio-group v-model:value="form.auth!.addTo" size="small">
                    <a-radio value="header">添加到 Header</a-radio>
                    <a-radio value="query">添加到 Query 参数</a-radio>
                  </a-radio-group>
                </div>

                <div v-else-if="authKind === 'oauth2'" class="auth-form">
                  <a-input
                    v-model:value="form.auth!.tokenUrl"
                    placeholder="Token URL，如 https://auth.example.com/oauth/token"
                    allow-clear
                  />
                  <a-input v-model:value="form.auth!.clientId" placeholder="Client ID" allow-clear />
                  <a-input-password
                    v-model:value="form.auth!.clientSecret"
                    placeholder="Client Secret"
                    allow-clear
                  />
                  <a-input v-model:value="form.auth!.scope" placeholder="Scope（可选，空格分隔）" allow-clear />
                  <div class="oauth-row">
                    <a-button size="small" :loading="oauthLoading" @click="fetchOauthToken">
                      获取令牌
                    </a-button>
                    <span class="header-hint">
                      {{ form.auth!.token ? '已获取令牌，发送时自动带 Authorization: Bearer' : 'Client Credentials 模式，令牌仅保存在本机' }}
                    </span>
                  </div>
                </div>

                <div v-else class="empty-hint">该请求未使用认证，可直接在 Headers 中手动添加 Authorization</div>

                <div class="auth-tip">若 Headers 中已手动填写 Authorization，则以手动填写的内容为准。</div>
              </div>
            </a-tab-pane>
            <a-tab-pane key="body">
              <template #tab>
                Body <span v-if="form.bodyType !== 'none'" class="tab-count">{{ form.bodyType }}</span>
              </template>
              <div class="tab-body body-tab">
                <div class="body-head">
                  <a-radio-group v-model:value="form.bodyType" size="small" button-style="solid">
                    <a-radio-button v-for="t in bodyTypes" :key="t.value" :value="t.value">
                      {{ t.label }}
                    </a-radio-button>
                  </a-radio-group>
                  <div class="body-actions">
                    <a-button
                      v-if="form.bodyType === 'json' || form.bodyType === 'raw'"
                      size="small"
                      :loading="formattingBody"
                      :disabled="!form.body.trim()"
                      :title="form.bodyType === 'raw' ? 'Raw 内容按 JSON / XML 自动识别并格式化' : '格式化 JSON（自动兼容单引号、尾逗号、缺少逗号、注释等常见写法）'"
                      @click="formatBody"
                    >
                      <template #icon><FormatPainterOutlined /></template>
                      {{ form.bodyType === 'json' ? '格式化 JSON' : '格式化' }}
                    </a-button>
                    <a-button
                      v-if="form.bodyType === 'json' || form.bodyType === 'raw'"
                      size="small"
                      :disabled="!form.body.trim()"
                      @click="replaceOpen = !replaceOpen"
                    >
                      批量替换
                    </a-button>
                    <button
                      v-if="form.bodyType === 'json' && (jsonStatus.kind === 'valid' || jsonStatus.kind === 'loose' || jsonStatus.kind === 'invalid')"
                      type="button"
                      class="body-json-chip"
                      :class="`is-${jsonStatus.kind}`"
                      :title="jsonStatus.kind === 'invalid' ? '点击定位到错误位置' : jsonStatus.kind === 'loose' ? '点击按宽松模式修复并格式化' : '当前正文是标准 JSON'"
                      @click="jsonStatus.kind === 'invalid' ? locateBodyError() : jsonStatus.kind === 'loose' ? formatBody() : undefined"
                    >
                      <span class="body-json-dot" />
                      {{ jsonStatusLabel }}
                    </button>
                    <span
                      v-if="form.body && bodySizeApplies"
                      class="body-size mono"
                      :class="bodyLevel"
                    >{{ fmtSize(bodySize) }}</span>
                  </div>
                </div>

                <div v-if="form.bodyType === 'json' && jsonStatus.kind === 'loose'" class="body-json-alert loose">
                  <WarningOutlined />
                  <span class="body-json-error-text">
                    检测到 {{ jsonRepairText }}，正文不是标准 JSON；格式化会自动修正这些写法。
                  </span>
                  <a-button size="small" type="link" :loading="formattingBody" @click="formatBody">
                    立即修复
                  </a-button>
                </div>
                <div v-else-if="form.bodyType === 'json' && jsonStatus.kind === 'invalid'" class="body-json-alert invalid">
                  <ExclamationCircleOutlined />
                  <span class="body-json-error-text">JSON 语法错误：{{ jsonStatus.message }}</span>
                  <a-button v-if="jsonStatus.line" size="small" type="link" @click="locateBodyError">
                    <template #icon><AimOutlined /></template>
                    定位到第 {{ jsonStatus.line }} 行
                  </a-button>
                </div>

                <div v-if="bodySizeApplies && bodyLevel !== 'ok'" class="body-alert" :class="bodyLevel">
                  <template v-if="bodyLevel === 'blocked'">
                    请求体 {{ fmtSize(bodySize) }}，已超过 {{ fmtSize(REQUEST_BODY_MAX_BYTES) }} 上限，
                    发送会被拒绝；请改用文件上传，或把内容拆成多个请求。
                  </template>
                  <template v-else>
                    请求体 {{ fmtSize(bodySize) }}，超过 {{ fmtSize(REQUEST_BODY_WARN_BYTES) }} 建议值；
                    自动保存、发送与复制都会明显变慢。
                  </template>
                </div>

                <div
                  v-if="replaceOpen && (form.bodyType === 'json' || form.bodyType === 'raw')"
                  class="replace-bar"
                >
                  <a-input
                    v-model:value="replaceFind"
                    size="small"
                    allow-clear
                    placeholder="查找内容"
                    class="replace-find"
                    @keydown.esc="replaceOpen = false"
                  />
                  <a-input
                    v-model:value="replaceWith"
                    size="small"
                    allow-clear
                    placeholder="替换为（留空即删除）"
                    class="replace-with"
                    @keydown.esc="replaceOpen = false"
                  />
                  <a-checkbox v-model:checked="replaceCase">区分大小写</a-checkbox>
                  <span class="replace-count mono">
                    {{ replaceFind ? `${replaceCount} 处匹配` : '输入查找内容' }}
                  </span>
                  <a-button
                    size="small"
                    type="primary"
                    :disabled="!replaceFind || !replaceCount"
                    @click="applyReplaceAll"
                  >
                    全部替换
                  </a-button>
                  <a-button size="small" type="text" @click="replaceOpen = false">关闭</a-button>
                </div>

                <div v-if="form.bodyType === 'multipart'" class="multipart">
                  <div class="multipart-head">
                    <span>字段</span>
                    <span>类型</span>
                    <span>值 / 文件</span>
                    <span />
                    <a-button size="small" @click="addMultipartField('text')">
                      <template #icon><PlusOutlined /></template>
                      文本字段
                    </a-button>
                    <a-button size="small" @click="addMultipartField('file')">
                      <template #icon><PlusOutlined /></template>
                      文件字段
                    </a-button>
                  </div>
                  <div v-for="(field, index) in multipartFields" :key="index" class="multipart-row">
                    <a-checkbox v-model:checked="field.enabled" />
                    <a-input v-model:value="field.key" size="small" placeholder="字段名" />
                    <a-select v-model:value="field.kind" size="small" class="multipart-kind">
                      <a-select-option value="text">文本</a-select-option>
                      <a-select-option value="file">文件</a-select-option>
                    </a-select>
                    <template v-if="field.kind === 'file'">
                      <a-input v-model:value="field.value" size="small" placeholder="文件路径" readonly />
                      <a-button size="small" @click="pickFileForField(index)">选择</a-button>
                    </template>
                    <a-input v-else v-model:value="field.value" size="small" placeholder="字段值" />
                    <a-button size="small" danger type="text" @click="removeMultipartField(index)">
                      <template #icon><DeleteOutlined /></template>
                    </a-button>
                  </div>
                  <div v-if="!multipartFields.length" class="empty-hint">还没有字段，点击右上角添加</div>
                  <div class="header-hint">Content-Type 会自动设为 multipart/form-data（含 boundary），无需手动填写</div>
                  <div class="header-hint">{{ uploadFileHint }}</div>
                </div>

                <div v-else-if="form.bodyType === 'binary'" class="binary">
                  <a-input v-model:value="binaryPath" placeholder="选择要上传的文件" readonly />
                  <a-button @click="pickBinaryFile">选择文件</a-button>
                  <span class="header-hint">
                    默认以 application/octet-stream 发送，可在 Headers 中覆盖 Content-Type；{{ uploadFileHint }}
                  </span>
                </div>

                <div v-else-if="form.bodyType === 'graphql'" class="graphql">
                  <div class="gql-schema-bar">
                    <a-button size="small" :loading="gqlSchemaLoading" @click="fetchGraphqlSchema">
                      获取 Schema
                    </a-button>
                    <a-button
                      size="small"
                      type="text"
                      :disabled="!gqlSchema"
                      @click="gqlSchemaOpen = !gqlSchemaOpen"
                    >
                      {{ gqlSchemaOpen ? '收起字段' : '浏览字段' }}
                    </a-button>
                    <span v-if="gqlSchema" class="header-hint">
                      已缓存 · 点击字段名插入到光标处
                    </span>
                    <span v-else-if="gqlSchemaError" class="gql-error">{{ gqlSchemaError }}</span>
                    <span v-else class="header-hint">未获取 Schema 时仍可直接编辑 Query</span>
                  </div>
                  <div v-if="gqlSchemaOpen && gqlSchema" class="gql-schema-panel">
                    <a-input
                      v-model:value="gqlSchemaFilter"
                      size="small"
                      placeholder="搜索类型 / 字段"
                      allow-clear
                    />
                    <div class="gql-schema-list">
                      <div v-for="type in filteredGqlTypes" :key="type.name" class="gql-schema-type">
                        <div class="gql-type-head">
                          <span class="gql-type-kind">{{ type.kind }}</span>
                          <span class="gql-type-name">{{ type.name }}</span>
                        </div>
                        <div
                          v-for="field in type.fields"
                          :key="field.name"
                          class="gql-field"
                          :title="field.type"
                          @click="insertGraphqlField(field.name)"
                        >
                          <span class="gql-field-name">{{ field.name }}</span>
                          <span class="gql-field-type mono">{{ field.type }}</span>
                        </div>
                        <div
                          v-for="value in type.values"
                          :key="value"
                          class="gql-field"
                          @click="insertGraphqlField(value)"
                        >
                          <span class="gql-field-name">{{ value }}</span>
                          <span class="gql-field-type mono">enum</span>
                        </div>
                      </div>
                      <div v-if="!filteredGqlTypes.length" class="empty-hint">没有匹配的类型</div>
                    </div>
                  </div>
                  <div class="script-label">Query</div>
                  <CodeArea
                    :key="'gql-query-' + requestId"
                    ref="gqlQueryAreaRef"
                    v-model="gqlQuery"
                    fill
                    searchable
                    :rows="9"
                    placeholder="query { user(id: 1) { id name } }"
                  />
                  <div class="script-label">Variables（JSON 对象，可留空）</div>
                  <CodeArea
                    :key="'gql-vars-' + requestId"
                    v-model="gqlVarsText"
                    fill
                    searchable
                    :rows="5"
                    placeholder='{"id": 1}'
                  />
                  <div v-if="gqlVarsError" class="gql-error">{{ gqlVarsError }}</div>
                </div>

                <div v-else-if="form.bodyType === 'form'" class="form-fields">
                  <KeyValueEditor
                    v-model="formFields"
                    :show-check="false"
                    key-placeholder="字段名"
                    value-placeholder="字段值"
                  />
                  <div class="header-hint" v-pre>
                    发送时自动按 application/x-www-form-urlencoded 编码，{{变量}} 保持原样
                  </div>
                </div>

                <CodeArea
                  v-else-if="form.bodyType !== 'none'"
                  :key="'body-' + requestId"
                  ref="bodyAreaRef"
                  v-model="form.body"
                  fill
                  searchable
                  :rows="14"
                  :language="form.bodyType === 'json' ? 'json' : 'plain'"
                  :error-line="form.bodyType === 'json' ? jsonErrorLine : 0"
                  placeholder='{"name":"fink"}'
                />
                <div v-else class="empty-hint">该请求没有 Body</div>
              </div>
            </a-tab-pane>
            <a-tab-pane key="script" tab="脚本">
              <div class="tab-body">
                <div class="script-label script-label-row">
                  <span>前置脚本（发送前执行，可生成/修改请求参数）</span>
                  <a-select
                    v-model:value="preExample"
                    :options="preExampleOptions"
                    size="small"
                    class="script-example"
                    placeholder="插入示例"
                    @change="insertExample('pre', $event)"
                  />
                </div>
                <a-textarea
                  v-model:value="form.preScript"
                  class="mono script-input"
                  :rows="7"
                  placeholder="// 例如&#10;request.body = JSON.stringify({ id: Date.now(), name: 'fink' })&#10;vars.set('traceId', 'req-' + Date.now())"
                />
                <div class="script-label script-label-row">
                  <span>后置脚本 / 测试断言（收到响应后执行）</span>
                  <a-select
                    v-model:value="postExample"
                    :options="postExampleOptions"
                    size="small"
                    class="script-example"
                    placeholder="插入示例"
                    @change="insertExample('post', $event)"
                  />
                </div>
                <a-textarea
                  v-model:value="form.postScript"
                  class="mono script-input"
                  :rows="7"
                  placeholder="// 例如&#10;test('状态码为 200', () => assert(response.status === 200))"
                />
                <div class="script-hint">
                  可用：<code>request</code>（method / url / headers / params / body）、
                  <code>response</code>（status / headers / body / json()）、
                  <code>vars</code>（get / set / unset）、<code>console</code>、
                  <code>rsa.publicEncrypt(明文, 公钥)</code>（PKCS#1 v1.5，返回 Base64，等价 Java 的 RSAUtils.publicEncrypt）、
                  <code>cipher</code>（aes / des / tripleDes 加解密，md5 / sha1 / sha256、hmacSha1 / hmacSha256、base64 / hex 编解码）；后置脚本另有
                  <code>test(name, fn)</code>、<code>assert(条件, 提示)</code>。变量可用 <code v-pre>{{name}}</code> 写入 URL、Header 或 Body。
                </div>
              </div>
            </a-tab-pane>
            <a-tab-pane key="requestEntity">
              <template #tab>
                请求实体
                <span v-if="requestEntityCount" class="tab-count">{{ requestEntityCount }}</span>
              </template>
              <div class="tab-body">
                <RequestEntityEditor
                  v-model="form.requestEntity"
                  target="request"
                  :request-id="form.id"
                  :body="form.body"
                  :body-type="form.bodyType"
                />
              </div>
            </a-tab-pane>
          </a-tabs>
        </div>

        <div v-if="isRealtime" class="res-pane fm-card realtime-pane">
          <div class="res-head">
            <span class="pane-title">
              <span class="pane-dot res" />
              {{ requestProtocol === 'websocket' ? 'WebSocket' : 'SSE' }} 实时消息
            </span>
            <span class="status-pill mono" :class="{ ok: rtStatus?.state === 'open', bad: rtStatus?.state === 'error' }">
              {{ rtStateText }}
            </span>
            <template v-if="rtStatus">
              <span class="meta-divider" />
              <span class="meta mono">{{ rtStatus.messageCount }} 条</span>
              <span class="meta-divider" />
              <span class="meta mono">{{ fmtSize(rtStatus.bytes) }}</span>
              <a-tooltip v-if="rtStatus.lastEventId" :title="`Last-Event-ID：${rtStatus.lastEventId}`">
                <span class="proto-pill mono">Last-ID</span>
              </a-tooltip>
            </template>
            <a-tooltip
              v-if="rtStatus?.closeReason || rtStatus?.error"
              :title="rtStatus?.error || rtStatus?.closeReason || ''"
            >
              <span class="proto-pill warn mono">{{ rtStatus?.error ? '出错' : '已关闭' }}</span>
            </a-tooltip>
            <span class="res-spacer" />
            <a-checkbox
              v-if="requestProtocol === 'sse'"
              v-model:checked="rtAutoReconnect"
              :disabled="rtConnected"
            >
              断线重连
            </a-checkbox>
            <a-select
              v-else
              v-model:value="rtPingMs"
              size="small"
              class="rt-ping"
              :disabled="rtConnected"
            >
              <a-select-option :value="0">不心跳</a-select-option>
              <a-select-option :value="15000">15s 心跳</a-select-option>
              <a-select-option :value="30000">30s 心跳</a-select-option>
              <a-select-option :value="60000">60s 心跳</a-select-option>
            </a-select>
            <a-button size="small" type="text" :disabled="!rtEvents.length" @click="clearRealtimeLog">
              清空
            </a-button>
          </div>

          <div v-if="!rtSessionId && !rtEvents.length" class="res-standby">
            <div class="res-empty">
              <div class="res-empty-icon">⇄</div>
              <div class="res-empty-title">
                {{ requestProtocol === 'websocket' ? '连接 WebSocket' : '订阅 SSE 流' }}
              </div>
              <div class="res-empty-desc">
                填写地址后点「连接」。{{
                  requestProtocol === 'websocket'
                    ? '支持 ws:// 与 wss://，文本消息逐条显示；单连接最多 5000 条 / 10 MB。'
                    : '使用 GET 建立流，支持 event / id / data / retry，断线按 Last-Event-ID 续传。'
                }}
              </div>
            </div>
          </div>
          <div v-else class="realtime-body">
            <div ref="rtListEl" class="realtime-list">
              <div v-for="(event, index) in rtEvents" :key="index" class="realtime-item" :class="`t-${event.type}`">
                <span class="rt-time mono">{{ formatDateTime(event.ts) }}</span>
                <span class="rt-kind">
                  <span v-if="event.protocol === 'websocket' && event.messageType === 'binary'" class="rt-tag">BIN</span>
                  <span v-else-if="event.type === 'sent'" class="rt-tag sent">SENT</span>
                  <span v-else-if="event.type === 'message'" class="rt-tag">MSG</span>
                  <span v-else class="rt-tag sys">{{ event.type.toUpperCase() }}</span>
                  <span v-if="event.event" class="rt-event-name">{{ event.event }}</span>
                  <span v-if="event.id" class="rt-event-id mono">#{{ event.id }}</span>
                </span>
                <span class="rt-data mono">{{ realtimePreview(event) }}</span>
              </div>
              <div v-if="!rtEvents.length" class="empty-hint">已连接，等待消息…</div>
            </div>
            <div v-if="requestProtocol === 'websocket'" class="realtime-send">
              <a-input
                v-model:value="rtInput"
                class="mono"
                placeholder="发送文本消息（Enter 发送）"
                :disabled="rtStatus?.state !== 'open'"
                @press-enter="sendRealtime"
              />
              <a-button
                type="primary"
                :disabled="rtStatus?.state !== 'open' || !rtInput"
                @click="sendRealtime"
              >
                发送
              </a-button>
            </div>
          </div>
        </div>

        <div v-else class="res-pane fm-card">
          <div class="res-head">
            <span class="pane-title">
              <span class="pane-dot res" />
              响应
            </span>
            <a-tooltip v-if="result && resultSource === 'run'" :title="runSourceHint">
              <span class="proto-pill run-source mono">
                来自运行记录<template v-if="restoredRun"> · {{ fmtAgo(restoredRun.createdAt) }}</template>
                <template v-if="restoredRun?.responseBodyTruncated"> · 仅前 256KB</template>
              </span>
            </a-tooltip>
            <template v-if="result">
              <span class="meta-group">
                <span class="status-pill mono" :class="{ ok: result.status > 0 && result.status < 400, bad: result.status >= 400 || !result.status }">
                  {{ result.status || 'ERR' }}{{ result.statusText ? ` ${result.statusText}` : '' }}
                </span>
                <span class="meta mono">{{ result.durationMs }} ms</span>
                <span class="meta mono">{{ fmtSize(result.sizeBytes) }}</span>
                <a-tooltip v-if="result.httpVersion" :title="`实际协商协议：${result.httpVersion}`">
                  <span class="proto-pill mono">{{ result.httpVersion }}</span>
                </a-tooltip>
              </span>
              <span
                v-if="result.cancelled || result.retries.length || result.redirects.length || scriptSummary.hasOutput"
                class="meta-group meta-group-flags"
              >
                <a-tooltip
                  v-if="result.cancelled"
                  title="本次请求被手动停止，数据可能不完整"
                >
                  <span class="proto-pill warn mono">已停止</span>
                </a-tooltip>
                <a-tooltip
                  v-else-if="result.retries.length"
                  :title="`共发生 ${result.retries.length} 次重试`"
                >
                  <span class="proto-pill retry mono">重试 ×{{ result.retries.length }}</span>
                </a-tooltip>
                <a-tooltip
                  v-if="result.redirects.length"
                  :title="`跟随了 ${result.redirects.length} 跳重定向`"
                >
                  <span class="proto-pill mono">跳转 ×{{ result.redirects.length }}</span>
                </a-tooltip>
                <button
                  v-if="scriptLogs.length"
                  type="button"
                  class="script-log-pill mono"
                  :class="{ warn: scriptSummary.errorLogCount > 0 || scriptSummary.warnCount > 0 }"
                  :title="`查看脚本控制台输出（${scriptLogs.length} 条）`"
                  @click="responseTab = 'tests'"
                >
                  <CodeOutlined />
                  日志 {{ scriptLogs.length }}
                </button>
                <button
                  v-if="scriptAssertions.length"
                  type="button"
                  class="assert-pill mono clickable"
                  :class="{ bad: failedAssertions > 0 }"
                  title="查看断言与脚本输出"
                  @click="responseTab = 'tests'"
                >
                  {{ failedAssertions > 0 ? '✗' : '✓' }}
                  断言 {{ passedAssertions }}/{{ scriptAssertions.length }}
                </button>
              </span>
            </template>
            <button
              v-else-if="hasScriptOutput"
              type="button"
              class="script-log-pill mono"
              :class="{ bad: Boolean(scriptError) || failedAssertions > 0 }"
              title="查看脚本输出"
            >
              <CodeOutlined />
              脚本输出
            </button>
            <span class="res-spacer" />
            <span v-if="result && !result.error" class="res-actions">
              <a-button
                v-if="!isBinaryBody && !htmlPreviewActive"
                size="small"
                type="text"
                title="搜索响应（Ctrl+F）"
                @click="openResponseSearch"
              >
                <template #icon><SearchOutlined /></template>
              </a-button>
              <a-radio-group
                v-if="!isBinaryBody"
                v-model:value="responseView"
                size="small"
                button-style="solid"
                class="view-toggle"
              >
                <a-radio-button v-if="!htmlPreviewable" value="pretty">Pretty</a-radio-button>
                <a-radio-button value="raw">{{ htmlPreviewable ? '源码' : 'Raw' }}</a-radio-button>
                <a-radio-button v-if="htmlPreviewable" value="html">预览</a-radio-button>
              </a-radio-group>
              <a-button v-if="!isBinaryBody" size="small" type="text" @click="copyBody">复制</a-button>
              <a-button size="small" type="text" @click="isBinaryBody ? saveBinaryBody() : saveResponseBody()">
                另存为
              </a-button>
              <a-button size="small" type="text" :disabled="!runs.length && !result.body" @click="openDiff">对比</a-button>
            </span>
          </div>

          <div v-if="!result" class="res-standby" :class="{ 'has-script-output': hasScriptOutput }">
            <div v-if="hasScriptOutput" class="standby-script">
              <div class="standby-script-head">
                <span class="standby-script-title"><CodeOutlined /> 脚本执行结果</span>
                <span class="standby-script-hint">请求尚未发出或已中断，以下为脚本实际输出</span>
              </div>
              <ScriptOutputPanel
                :logs="scriptLogs"
                :assertions="scriptAssertions"
                :error="scriptError"
                :vars="scriptVars"
                :duration-ms="scriptMs"
                @clear-vars="resetScriptVars"
              />
            </div>
            <template v-else>
              <div v-if="!responseEntityCount" class="res-empty">
                <div class="res-empty-icon">⇥</div>
                <div class="res-empty-title">准备就绪</div>
                <div class="res-empty-desc">填写 URL 后点「发送」或按 Enter 查看响应结果</div>
              </div>
              <div v-else class="res-entity-fallback">
                <div class="res-entity-title">返回实体（暂无实时响应，显示上次保存的结构）</div>
                <RequestEntityEditor
                  v-model="form.responseEntity"
                  target="response"
                  :request-id="form.id"
                />
              </div>
            </template>
          </div>
          <template v-else>
            <a-alert v-if="result.error" type="error" :message="result.error" show-icon style="margin: 12px 14px" />
            <a-tabs v-model:active-key="responseTab" size="small" class="tabs res-tabs">
              <a-tab-pane key="body">
                <template #tab>
                  Body
                  <span class="tab-count">{{ bodyTabBadge }}</span>
                </template>

                <!-- 二进制 / 超大响应：已落盘，不塞进文本框 -->
                <div v-if="isBinaryBody" class="binary-body">
                  <div v-if="isImageBody && bodyPreviewSrc" class="binary-preview">
                    <img :src="bodyPreviewSrc" :alt="`响应图片 ${result.status}`" />
                  </div>
                  <div v-else class="binary-icon">{{ isPdfBody ? 'PDF' : 'BIN' }}</div>
                  <div class="binary-meta">
                    <div class="binary-title">
                      {{ isPdfBody ? 'PDF 文档' : isImageBody ? '图片' : '二进制响应' }}
                      <span class="mono binary-size">{{ fmtSize(result.bodyBytes || result.sizeBytes) }}</span>
                    </div>
                    <div class="binary-desc">
                      <template v-if="resultSource === 'run'">
                        运行记录只保存文本正文，二进制内容无法从历史恢复；请重新发送后再查看或另存。
                      </template>
                      <template v-else>
                        该响应不是文本内容（{{ bodyKind === 'binary' ? '二进制' : bodyKind }}），
                        已完整保存到本机，不载入编辑器以避免卡死。点「另存为」导出到你需要的位置。
                      </template>
                    </div>
                    <div v-if="result.rawBytes && result.rawBytes !== result.bodyBytes" class="binary-desc">
                      压缩传输：{{ fmtSize(result.rawBytes) }} → 解压后 {{ fmtSize(result.bodyBytes) }}
                    </div>
                    <div v-if="bodyAbsPath" class="binary-path mono" :title="bodyAbsPath">
                      {{ bodyAbsPath }}
                    </div>
                    <div v-else-if="bodyPreviewError" class="binary-desc bad">
                      {{ bodyPreviewError }}
                    </div>
                    <div class="binary-actions">
                      <a-button size="small" type="primary" @click="saveBinaryBody">另存为</a-button>
                      <a-button size="small" :disabled="!bodyAbsPath" @click="openBodyFolder">
                        打开所在目录
                      </a-button>
                      <a-button size="small" @click="copyBodyPath">复制路径</a-button>
                    </div>
                  </div>
                </div>

                <template v-else>
                  <div v-if="result.bodyOmitted" class="truncate-hint">
                    响应较大（{{ fmtSize(result.sizeBytes) }}），切换页面时未在内存保留正文；请重新发送或查看运行记录
                  </div>
                  <div v-else-if="result.bodyFile" class="truncate-hint">
                    完整响应（{{ fmtSize(result.bodyBytes || result.sizeBytes) }}）已落盘到本机，编辑器只加载前 5MB；
                    点「另存为」导出的是完整文件。
                  </div>
                  <div v-else-if="result.truncated" class="truncate-hint">响应体超过 5MB，已截断显示</div>
                  <div v-if="htmlPreviewActive" class="res-body-wrap">
                    <div class="html-preview-note">
                      沙箱预览：脚本、表单与弹窗已禁用；查看源码请切回「源码」
                    </div>
                    <iframe
                      class="html-preview-frame"
                      :srcdoc="result.body"
                      sandbox=""
                      referrerpolicy="no-referrer"
                      :title="`HTML 响应预览 ${result.status}`"
                    />
                  </div>
                  <div v-else class="res-body-wrap">
                    <ResponseBody
                      ref="responseBodyRef"
                      :text="responseBodyText"
                      :language="responseLanguage"
                    />
                  </div>
                </template>
              </a-tab-pane>
              <a-tab-pane key="headers">
                <template #tab>
                  Headers <span class="tab-count">{{ responseHeaders.length }}</span>
                </template>
                <div class="res-header-pane">
                <div class="res-header-tools">
                  <a-input
                    v-model:value="responseHeaderQuery"
                    size="small"
                    allow-clear
                    placeholder="筛选名称或值"
                    class="res-header-filter"
                  />
                  <span class="res-header-count">{{ filteredResponseHeaders.length }} / {{ responseHeaders.length }}</span>
                  <a class="res-header-copy" @click="copyResponseHeaders">复制全部</a>
                </div>
                <div class="res-header-list">
                  <div v-for="h in filteredResponseHeaders" :key="h.key" class="res-header-row">
                    <span class="mono hk">{{ h.key }}</span>
                    <span class="mono hv">{{ h.value }}</span>
                  </div>
                  <div v-if="!filteredResponseHeaders.length" class="empty-hint">
                    {{ responseHeaderQuery ? '没有匹配的响应头' : '这次响应没有返回请求头' }}
                  </div>
                  <div v-if="result.ignoredHeaders.length" class="ignored-headers">
                    <div class="ignored-title">因 HTTP/2 被剔除的请求头</div>
                    <div class="ignored-list mono">{{ result.ignoredHeaders.join('、') }}</div>
                    <div class="ignored-hint">
                      HTTP/2 禁止这些逐跳头（connection / keep-alive / transfer-encoding 等），
                      发送时已自动忽略；如果你需要它们生效，把协议切到 HTTP/1.1。
                    </div>
                  </div>
                </div>
                </div>
              </a-tab-pane>

              <a-tab-pane key="sent">
                <template #tab>
                  实际请求
                  <span
                    v-if="sentPreview.unresolved.length"
                    class="tab-count bad"
                  >{{ sentPreview.unresolved.length }}</span>
                </template>
                <div class="sent-panel">
                  <div v-if="sentPreview.unresolved.length" class="sent-warn">
                    这些变量在当前环境里没有定义，会原样带占位符发出：
                    <span class="mono sent-warn-list">{{ sentPreview.unresolved.join('、') }}</span>
                  </div>

                  <div class="sent-block">
                    <div class="sent-row-head">
                      <span class="sent-label">请求行</span>
                      <span class="sent-spacer" />
                      <a class="sent-copy" @click="copySentUrl">复制地址</a>
                    </div>
                    <div class="sent-line mono">
                      <span class="sent-method" :class="`m-${form.method}`">{{ sentPreview.method }}</span>
                      <span class="sent-url">{{ sentPreview.url || '（未填写 URL）' }}</span>
                    </div>
                  </div>

                  <div v-if="sentPreview.bodyType !== 'none'" class="sent-block">
                    <div class="sent-row-head">
                      <span class="sent-label">正文</span>
                    </div>
                    <div class="sent-line mono">
                      <span>{{ sentPreview.bodyType }}</span>
                      <template v-if="sentPreview.bodyBytes">
                        <span class="sent-dot">·</span>
                        <span>{{ fmtSize(sentPreview.bodyBytes) }}</span>
                      </template>
                      <template v-else>
                        <span class="sent-dot">·</span>
                        <span class="sent-hint-inline">文件内容不在此展开</span>
                      </template>
                    </div>
                  </div>

                  <div class="sent-block sent-block-grow">
                    <div class="sent-row-head">
                      <span class="sent-label">
                        请求头
                        <em>
                          {{ filteredSentHeaders.length }}<template
                            v-if="sentHeaderQuery"
                          > / {{ sentPreview.headers.length }}</template>
                        </em>
                      </span>
                      <a-input
                        v-model:value="sentHeaderQuery"
                        size="small"
                        allow-clear
                        placeholder="筛选名称或值"
                        class="sent-filter"
                      />
                      <a class="sent-copy" @click="copySentHeaders">复制全部</a>
                    </div>
                    <div class="res-header-list sent-header-list">
                      <div v-for="h in filteredSentHeaders" :key="h.key" class="res-header-row">
                        <span class="mono hk">{{ h.key }}</span>
                        <span class="mono hv">{{ h.value || '（空）' }}</span>
                        <span class="sent-src" :class="`s-${h.source}`">
                          {{ HEADER_SOURCE_TEXT[h.source] ?? h.source }}
                        </span>
                      </div>
                      <div v-if="!filteredSentHeaders.length" class="empty-hint">
                        {{ sentHeaderQuery ? '没有匹配的请求头' : '这条请求没有请求头' }}
                      </div>
                    </div>
                  </div>

                  <div class="sent-note">
                    Host、User-Agent、Accept-Encoding、Content-Length 等由 HTTP 客户端与网络层补齐，不在此列出；
                    Form-Data 的 Content-Type（含 boundary）也由客户端生成，此处不展示{{
                      sentPreview.secretVars.length
                        ? '；敏感变量只保留占位符，不显示实际值'
                        : ''
                    }}。
                  </div>
                </div>
              </a-tab-pane>

              <a-tab-pane key="timing">
                <template #tab>
                  计时
                </template>
                <div class="timing-panel">
                  <div v-if="!timings" class="empty-hint">
                    本次请求没有采集到耗时分解（可能在使用直连或旧版本记录）。
                  </div>
                  <template v-else>
                    <div class="timing-total">
                      <span class="timing-total-label">总耗时</span>
                      <span class="timing-total-value mono">{{ Math.round(timings.totalMs) }} ms</span>
                    </div>
                    <div class="waterfall">
                      <div v-for="row in timingRows" :key="row.key" class="wf-row">
                        <span class="wf-label">{{ row.label }}</span>
                        <div class="wf-track">
                          <div
                            class="wf-bar"
                            :style="{
                              left: `${row.offset}%`,
                              width: `${row.width}%`,
                              background: row.color,
                            }"
                            :title="`${row.label}：${row.ms.toFixed(1)} ms（${row.hint}）`"
                          />
                        </div>
                        <span class="wf-value mono">{{ row.ms.toFixed(1) }} ms</span>
                      </div>
                    </div>
                    <div v-if="timingNotes.length" class="timing-notes">
                      <div v-for="(note, index) in timingNotes" :key="index" class="timing-note">
                        · {{ note }}
                      </div>
                    </div>

                    <div v-if="result.redirects.length" class="timing-block">
                      <div class="timing-block-title">重定向链（{{ result.redirects.length }} 跳）</div>
                      <div v-for="(hop, index) in result.redirects" :key="index" class="hop-row">
                        <span class="hop-index mono">{{ index + 1 }}</span>
                        <span class="hop-status mono" :class="{ bad: hop.status >= 400 }">{{ hop.status }}</span>
                        <span class="hop-host mono">{{ hop.host }}</span>
                        <span class="hop-loc mono" :title="hop.location">{{ hop.location }}</span>
                        <span class="hop-ms mono">{{ hop.durationMs.toFixed(1) }} ms</span>
                      </div>
                    </div>

                    <div v-if="result.retries.length" class="timing-block">
                      <div class="timing-block-title">重试记录（{{ result.retries.length }} 次）</div>
                      <div v-for="(item, index) in result.retries" :key="index" class="hop-row">
                        <span class="hop-index mono">#{{ item.attempt }}</span>
                        <span class="hop-status mono" :class="{ bad: item.status >= 400 || !item.status }">
                          {{ item.status || 'ERR' }}
                        </span>
                        <span class="hop-loc mono" :title="item.error || ''">{{ item.error || '按状态码重试' }}</span>
                        <span class="hop-ms mono">等待 {{ item.delayMs }} ms</span>
                      </div>
                    </div>
                  </template>
                </div>
              </a-tab-pane>
              <a-tab-pane key="tests">
                <template #tab>
                  脚本输出
                  <span
                    v-if="scriptAssertions.length"
                    class="tab-count"
                    :class="{ bad: failedAssertions > 0, ok: failedAssertions === 0 }"
                  >
                    {{ passedAssertions }}/{{ scriptAssertions.length }}
                  </span>
                  <span
                    v-else-if="scriptLogs.length"
                    class="tab-count"
                    :class="{ bad: scriptSummary.errorLogCount > 0 }"
                  >{{ scriptLogs.length }}</span>
                  <span v-else-if="scriptError" class="tab-count bad">!</span>
                </template>
                <div class="test-panel">
                  <ScriptOutputPanel
                    :logs="scriptLogs"
                    :assertions="scriptAssertions"
                    :error="scriptError"
                    :vars="scriptVars"
                    :duration-ms="scriptMs"
                    empty-text="本次请求没有脚本输出。在「脚本」页的前置 / 后置脚本中使用 console.log() 或 test() 后会显示在这里。"
                    @clear-vars="resetScriptVars"
                  />
                </div>
              </a-tab-pane>
              <a-tab-pane key="responseEntity">
                <template #tab>
                  返回实体
                  <span v-if="responseEntityCount" class="tab-count">{{ responseEntityCount }}</span>
                </template>
                <div class="tab-body">
                  <RequestEntityEditor
                    v-model="form.responseEntity"
                    target="response"
                    :request-id="form.id"
                  />
                </div>
              </a-tab-pane>
            </a-tabs>
          </template>
        </div>
      </div>

      <section ref="runsPanelEl" class="runs-panel" :class="{ collapsed: !runsOpen }">
        <div class="runs-head">
          <button class="runs-toggle" @click="runsOpen = !runsOpen">
            <span class="run-caret" :class="{ open: runsOpen }">›</span>
            运行历史
            <span class="runs-count">{{ runs.length }}</span>
          </button>
          <span class="runs-hint">每次发送自动记录请求参数、响应与耗时，该接口保留最近 200 条</span>
          <div class="runs-actions">
            <a-spin v-if="runsLoading" size="small" />
            <a v-if="runs.length" class="runs-clear" @click="clearRuns">清空</a>
          </div>
        </div>

        <div v-if="runsOpen" class="runs-body">
          <div v-if="!runs.length" class="runs-empty">
            还没有运行记录，发送一次请求后会自动记录在这里
          </div>
          <template v-else>
            <div class="run-row run-row-head">
              <span>时间</span>
              <span>方法</span>
              <span>状态</span>
              <span>耗时</span>
              <span>大小</span>
              <span>URL</span>
              <span />
            </div>
            <template v-for="run in pagedRuns" :key="run.id">
              <div
                class="run-row"
                :class="{ active: expandedRunId === run.id }"
                @click="toggleRun(run)"
              >
                <span class="run-time mono">{{ fmtRunTime(run.createdAt) }}</span>
                <span class="run-method mono">{{ run.method }}</span>
                <span class="run-status mono" :style="{ color: runStatusColor(run.responseStatus) }">
                  {{ run.responseStatus || 'ERR' }}
                </span>
                <span class="run-dur mono">{{ run.durationMs }} ms</span>
                <span class="run-size mono">{{ fmtSize(run.sizeBytes) }}</span>
                <span class="run-url mono" :title="run.url">{{ run.url }}</span>
                <span class="run-caret" :class="{ open: expandedRunId === run.id }">›</span>
              </div>

              <div v-if="expandedRunId === run.id" class="run-detail">
                <div v-if="runDetailLoading.has(run.id)" class="runs-empty run-detail-loading">
                  正在加载运行详情…
                </div>
                <template v-else>
                  <div class="run-col">
                    <div class="run-col-title">请求参数</div>
                    <div class="run-line">
                      <span class="rk">URL</span>
                      <span class="rv mono">{{ run.url }}</span>
                    </div>
                    <div v-for="p in runParams(run)" :key="`p-${p.key}-${p.value}`" class="run-line">
                      <span class="rk">{{ p.key }}</span>
                      <span class="rv mono">{{ p.value }}</span>
                    </div>
                    <div v-for="h in runRequestHeaders(run)" :key="`h-${h.key}-${h.value}`" class="run-line">
                      <span class="rk">{{ h.key }}</span>
                      <span class="rv mono">{{ h.value }}</span>
                    </div>
                    <div v-if="runBodyText(run)" class="run-block">
                      <div class="run-col-title">
                        请求 Body · {{ run.bodyType }}
                        <span v-if="run.requestBodyTruncated" class="run-col-meta mono">
                          已截断 · 原 {{ fmtSize(run.requestBodySize) }}
                        </span>
                      </div>
                      <pre class="mono run-pre">{{ prettyRunBody(runBodyText(run)) }}</pre>
                    </div>
                    <div
                      v-else-if="!runHasExtraParams(run)"
                      class="runs-empty"
                    >
                      该次请求没有额外参数
                    </div>
                  </div>

                  <div class="run-col">
                    <div class="run-col-title">
                      响应
                      <span class="mono run-col-status" :style="{ color: runStatusColor(run.responseStatus) }">
                        {{ run.responseStatus || 'ERR' }} {{ run.responseStatusText }}
                      </span>
                      <span class="run-col-meta mono">
                        {{ run.durationMs }} ms · 响应体 {{ fmtSize(run.responseBodySize) }}
                      </span>
                    </div>
                    <div v-if="run.error" class="run-error">{{ run.error }}</div>
                    <template v-else>
                      <div v-for="[k, v] in runHeaders(run.id)" :key="k" class="run-line">
                        <span class="rk">{{ k }}</span>
                        <span class="rv mono">{{ v }}</span>
                      </div>
                      <pre v-if="runResponseText(run)" class="mono run-pre">{{ prettyRunBody(runResponseText(run)) }}</pre>
                      <div v-else class="runs-empty">响应体为空</div>
                      <div v-if="run.responseBodyTruncated" class="runs-empty">
                        响应体已截断存储，完整大小 {{ fmtSize(run.responseBodySize) }}
                      </div>
                    </template>
                  </div>
                </template>
              </div>
            </template>

            <div v-if="runs.length > RUNS_PAGE_SIZE" class="runs-pager">
              <span class="runs-pager-info">
                共 {{ runs.length }} 条 · 每页 {{ RUNS_PAGE_SIZE }} 条
              </span>
              <a-pagination
                size="small"
                :current="runsPage"
                :page-size="RUNS_PAGE_SIZE"
                :total="runs.length"
                :show-size-changer="false"
                @change="setRunsPage"
              />
            </div>
          </template>
        </div>
      </section>
      </template>
      <div v-else class="workspace-empty">
        <div class="empty-icon"><FolderOpenOutlined /></div>
        <div class="empty-title">
          {{ quickOptions.length ? '选择接口开始调试' : '这个项目还没有接口' }}
        </div>
        <div class="empty-desc">
          {{
            quickOptions.length
              ? '从左侧接口树里选择要调试的接口，或继续新建、导入接口。'
              : '先新建一个接口，或导入 Postman / Apifox / OpenAPI 文件开始。'
          }}
        </div>
        <div class="empty-actions">
          <a-button type="primary" @click="openCreateRequest()">
            <template #icon><PlusOutlined /></template>
            新建接口
          </a-button>
          <a-dropdown :trigger="['click']">
            <a-button>
              <template #icon><ImportOutlined /></template>
              导入接口文件
              <DownOutlined class="empty-caret" />
            </a-button>
            <template #overlay>
              <a-menu @click="onSideImportMenu">
                <a-menu-item key="file">Postman / Apifox / HAR 文件</a-menu-item>
                <a-menu-item key="openapi">OpenAPI / Swagger 文件</a-menu-item>
                <a-menu-item key="bruno">Bruno 目录</a-menu-item>
                <a-menu-item key="curl">cURL 命令</a-menu-item>
              </a-menu>
            </template>
          </a-dropdown>
        </div>
        <div class="empty-stats">{{ sideCollectionCount }} 个集合 · {{ quickOptions.length }} 个接口</div>
      </div>
      </div>
    </div>

    <a-drawer
      v-model:open="codeOpen"
      placement="right"
      :width="580"
      title="代码片段"
      class="code-drawer"
    >
      <div class="code-hint">
        与 Postman 的 Code snippet 一致，可直接复制到终端、脚本或文档中；环境变量已按当前环境替换，敏感变量保持占位符。
      </div>
      <a-radio-group v-model:value="snippetKey" size="small" button-style="solid" class="code-tabs">
        <a-radio-button v-for="item in snippets" :key="item.key" :value="item.key">
          {{ item.label }}
        </a-radio-button>
      </a-radio-group>
      <div class="code-actions">
        <a-button size="small" :type="codeEditing ? 'default' : 'primary'" @click="copySnippet">
          <template #icon><CopyOutlined /></template>
          复制
        </a-button>
        <a-button v-if="!codeEditing" size="small" @click="startEditCode">
          <template #icon><EditOutlined /></template>
          编辑
        </a-button>
        <a-button v-else size="small" type="primary" @click="finishEditCode">
          <template #icon><CheckOutlined /></template>
          完成
        </a-button>
        <a-button v-if="isCodeEdited && !codeEditing" size="small" type="text" @click="resetCode">
          恢复生成内容
        </a-button>
        <span
          v-if="isCodeEdited"
          class="code-edited-badge"
          title="已手动修改，不再随当前请求自动更新；复制取当前文本"
        >
          已修改
        </span>
        <span class="code-file mono">{{ form.name || 'request' }} · {{ activeSnippet.language }}</span>
      </div>
      <textarea
        v-if="codeEditing"
        ref="codeAreaRef"
        v-model="codeEditText"
        class="code-block code-textarea mono"
        spellcheck="false"
      ></textarea>
      <pre v-else class="code-block mono">{{ activeCode }}</pre>
    </a-drawer>

    <a-modal
      v-model:open="cookieOpen"
      title="本机 Cookie"
      :width="760"
      :footer="null"
    >
      <div class="cookie-hint">
        响应中的 Set-Cookie 会自动保存到本机，发送请求时按域名与路径自动携带；也可手动添加用于登录态调试。
      </div>
      <div class="cookie-actions">
        <a-button size="small" :loading="cookieLoading" @click="loadCookies">刷新</a-button>
        <a-button size="small" danger @click="clearCookies">清空全部</a-button>
      </div>
      <a-table
        :data-source="cookies"
        :pagination="false"
        size="small"
        row-key="id"
        :scroll="{ y: 360 }"
        :locale="{ emptyText: '暂无 Cookie' }"
      >
        <a-table-column title="域名" data-index="domain" key="domain" ellipsis />
        <a-table-column title="路径" data-index="path" key="path" width="100" />
        <a-table-column title="名称" data-index="name" key="name" ellipsis />
        <a-table-column title="值" data-index="value" key="value" ellipsis />
        <a-table-column title="过期时间" key="expiresAt" width="170">
          <template #default="{ record }">
            <span class="mono">{{ record.expiresAt ? fmtTimeOf(record.expiresAt) : '会话' }}</span>
          </template>
        </a-table-column>
        <a-table-column title="操作" key="action" width="80">
          <template #default="{ record }">
            <a-button type="link" size="small" danger @click="removeCookie(record.id)">删除</a-button>
          </template>
        </a-table-column>
      </a-table>
    </a-modal>

    <a-modal
      v-model:open="diffOpen"
      title="响应对比"
      :width="980"
      :footer="null"
      class="diff-modal"
    >
      <div class="diff-toolbar">
        <a-radio-group v-model:value="diffUseCustom" size="small" button-style="solid">
          <a-radio-button :value="false" :disabled="!runs.length">对比历史运行</a-radio-button>
          <a-radio-button :value="true">对比自定义文本</a-radio-button>
        </a-radio-group>
        <a-select
          v-if="!diffUseCustom"
          v-model:value="diffBaseRunId"
          :options="diffRunOptions"
          size="small"
          class="diff-select"
          placeholder="选择基准运行"
        />
        <span class="diff-stat">
          <span class="add">+{{ diffSummary.added }}</span>
          <span class="del">-{{ diffSummary.removed }}</span>
        </span>
      </div>
      <a-textarea
        v-if="diffUseCustom"
        v-model:value="diffCustomText"
        class="mono diff-input"
        :rows="5"
        placeholder="粘贴基准响应体，与当前响应逐行对比"
      />
      <div class="diff-view">
        <pre v-if="diffResult.length" class="mono diff-pre"><span
          v-for="(line, index) in diffResult"
          :key="index"
          class="diff-line"
          :class="line.type"
        >{{ line.type === 'add' ? '+' : line.type === 'del' ? '-' : ' ' }} {{ line.text }}
</span></pre>
        <div v-else class="diff-empty">暂无可对比内容</div>
      </div>
    </a-modal>

    <a-modal
      v-model:open="sideModalOpen"
      :title="sideModalMode === 'collection' ? '新建集合' : '新建接口'"
      :confirm-loading="sideSaving"
      :width="400"
      ok-text="创建"
      cancel-text="取消"
      destroy-on-close
      @ok="submitSideCreate"
    >
      <div class="side-modal-form">
        <label class="side-modal-label">名称</label>
        <a-input
          v-model:value="sideModalName"
          class="side-name-input"
          placeholder="请输入名称"
          @press-enter="submitSideCreate"
        />
        <template v-if="sideModalMode === 'request'">
          <label class="side-modal-label">请求方法</label>
          <a-select v-model:value="sideModalMethod" class="side-modal-select">
            <a-select-option v-for="m in methods" :key="m" :value="m">{{ m }}</a-select-option>
          </a-select>
          <label class="side-modal-label">所属集合</label>
          <a-select
            v-model:value="sideModalCollectionId"
            class="side-modal-select"
            placeholder="选择集合"
          >
            <a-select-option v-for="c in collectionOptionList" :key="c.id" :value="c.id">
              {{ c.label }}
            </a-select-option>
          </a-select>
        </template>
        <template v-else>
          <label class="side-modal-label">上级集合</label>
          <a-select v-model:value="sideModalParentId" class="side-modal-select">
            <a-select-option :value="0">根目录（无上级）</a-select-option>
            <a-select-option v-for="c in collectionOptionList" :key="c.id" :value="c.id">
              {{ c.label }}
            </a-select-option>
          </a-select>
        </template>
      </div>
    </a-modal>

    <a-modal
      v-model:open="sideRenameOpen"
      title="重命名集合"
      :confirm-loading="sideSaving"
      :width="380"
      ok-text="保存"
      cancel-text="取消"
      destroy-on-close
      @ok="submitSideRename"
    >
      <div class="side-modal-form">
        <label class="side-modal-label">集合名称</label>
        <a-input
          v-model:value="sideRenameName"
          class="side-name-input"
          placeholder="请输入集合名称"
          @press-enter="submitSideRename"
        />
      </div>
    </a-modal>

    <a-modal
      v-model:open="sideCurlOpen"
      title="从 cURL 导入接口"
      :confirm-loading="sideSaving"
      :width="520"
      ok-text="导入"
      cancel-text="取消"
      destroy-on-close
      @ok="submitSideCurl"
    >
      <div class="side-modal-form">
        <label class="side-modal-label">cURL 命令</label>
        <a-textarea
          v-model:value="sideCurlText"
          :rows="6"
          class="side-curl-input"
          placeholder="curl 'https://api.example.com/users' -H 'Accept: application/json'"
        />
        <label class="side-modal-label">导入到集合</label>
        <a-select
          v-model:value="sideCurlCollectionId"
          class="side-modal-select"
          placeholder="不选则自动创建「cURL 导入」集合"
        >
          <a-select-option v-for="c in collectionOptionList" :key="c.id" :value="c.id">
            {{ c.label }}
          </a-select-option>
        </a-select>
      </div>
    </a-modal>

    <EnvironmentDrawer
      v-model:open="envDrawerOpen"
      :project-id="projectId"
      :active-id="envId"
      @select="envId = $event"
      @changed="onEnvsChanged"
    />

    <RequestHistoryDrawer
      v-model:open="historyOpen"
      :request-id="form.id ?? null"
      :request-name="form.name"
      @restored="onRevisionRestored"
    />

    <DocsPreviewDrawer
      v-model:open="docsOpen"
      scope="request"
      :target-id="form.id || 0"
      :project-id="projectId"
      :project-name="projectName"
      :default-environment-id="envId"
    />
  </a-spin>
  </div>
</template>

<style scoped>
/* 整页共用一个滚动：外层 .main 已经是 overflow:auto，
   这里让页面至少一屏高、内容多则自然撑高，请求/响应区不再被压扁 */
.editor-root {
  height: 100%;
}

.editor-root :deep(.ant-spin-nested-loading),
.editor-root :deep(.ant-spin-container) {
  height: 100%;
}

.editor-page {
  min-height: 100%;
  display: flex;
  flex-direction: row;
  align-items: stretch;
}

.editor-main {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

/* ---------- 左侧接口文件树（集合嵌套 + 折叠 + 新建/导入） ---------- */
.api-side {
  width: 236px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  align-self: stretch;
  background: var(--fm-surface);
  border-right: 1px solid var(--fm-border);
  transition: width 0.18s ease;
}

.api-side.collapsed {
  width: 42px;
}

.side-head {
  height: 46px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 6px 0 12px;
  border-bottom: 1px solid var(--fm-border);
}

.side-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
}

.side-total {
  font-size: 10.5px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.side-head-actions {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 2px;
}

.side-action,
.side-toggle {
  width: 26px;
  height: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  color: var(--fm-muted);
  font-size: 12.5px;
  cursor: pointer;
  transition: background-color 0.14s ease, color 0.14s ease;
}

.side-action:hover,
.side-toggle:hover {
  background: var(--glass-btn-bg-hover, var(--fm-surface-alt));
  color: var(--fm-text);
}

.side-action:disabled {
  opacity: 0.45;
  cursor: default;
}

.api-side.collapsed .side-head {
  padding: 0;
  justify-content: center;
}

.api-side.collapsed .side-head-actions {
  margin-left: 0;
}

.side-search {
  padding: 8px 8px 4px;
  flex-shrink: 0;
}

.side-search-input :deep(.ant-input-affix-wrapper),
.side-search-input.ant-input-affix-wrapper {
  height: 28px;
  font-size: 12px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  border-color: transparent;
  box-shadow: none;
}

.side-search-input :deep(.ant-input-prefix) {
  color: var(--fm-muted);
  font-size: 11px;
  margin-inline-end: 5px;
}

.side-tree {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px 6px 10px;
}

.side-empty {
  padding: 22px 8px 18px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  text-align: center;
  font-size: 11.5px;
  color: var(--fm-muted);
}

.side-empty-link {
  margin-top: 6px;
  padding: 2px 6px;
  border: none;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  color: var(--fm-primary);
  font-size: 11.5px;
  cursor: pointer;
}

.side-empty-link:hover {
  background: var(--fm-primary-soft);
}

.side-col {
  display: flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding-right: 4px;
  border-radius: var(--fm-radius-sm);
  color: var(--fm-text-2);
  font-size: 12px;
  cursor: pointer;
  user-select: none;
  transition: background-color 0.12s ease, color 0.12s ease;
}

.side-col:hover {
  background: var(--glass-btn-bg-hover, var(--fm-surface-alt));
  color: var(--fm-text);
}

.side-caret {
  flex-shrink: 0;
  width: 10px;
  font-size: 8.5px;
  color: var(--fm-muted);
  transition: transform 0.14s ease;
}

.side-caret.closed {
  transform: rotate(-90deg);
}

.side-folder {
  flex-shrink: 0;
  font-size: 12.5px;
  color: var(--fm-muted);
}

.side-col:hover .side-folder {
  color: var(--fm-text-2);
}

.side-col-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 500;
}

.side-count {
  flex-shrink: 0;
  margin-left: 2px;
  font-size: 10px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.side-col-plus {
  flex-shrink: 0;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  color: var(--fm-muted);
  font-size: 10px;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.12s ease, background-color 0.12s ease, color 0.12s ease;
}

.side-col:hover .side-col-plus,
.side-col-plus:focus-visible,
.side-col:hover .side-col-more,
.side-req:hover .side-col-more,
.side-req.active .side-col-more,
.side-col-more:focus-visible {
  opacity: 1;
}

.side-col-plus:hover {
  background: var(--fm-border);
  color: var(--fm-primary);
}

.side-more-wrap {
  display: inline-flex;
  flex-shrink: 0;
}

.side-col-more {
  flex-shrink: 0;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  color: var(--fm-muted);
  font-size: 12px;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.12s ease, background-color 0.12s ease, color 0.12s ease;
}

.side-col-more:hover {
  background: var(--fm-border);
  color: var(--fm-text);
}

.side-req {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 27px;
  margin: 1px 0;
  padding: 0 6px;
  border-radius: var(--fm-radius-sm);
  color: var(--fm-text-2);
  font-size: 12px;
  cursor: pointer;
  user-select: none;
  transition: background-color 0.12s ease, color 0.12s ease;
}

.side-req:hover {
  background: var(--glass-btn-bg-hover, var(--fm-surface-alt));
  color: var(--fm-text);
}

.side-req.active {
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-weight: 600;
}

.side-method {
  flex-shrink: 0;
  width: 36px;
  font-size: 9px;
  font-weight: 700;
  letter-spacing: 0.1px;
}

.side-method.m-GET {
  color: var(--fm-success);
}
.side-method.m-POST {
  color: var(--fm-warning);
}
.side-method.m-PUT {
  color: var(--fm-primary);
}
.side-method.m-PATCH {
  color: var(--fm-purple);
}
.side-method.m-DELETE {
  color: var(--fm-danger);
}
.side-method.m-HEAD,
.side-method.m-OPTIONS {
  color: var(--fm-muted);
}

.side-req-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.side-modal-form {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 4px;
}

.side-modal-label {
  margin-top: 8px;
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.side-modal-label:first-child {
  margin-top: 0;
}

.side-modal-select {
  width: 100%;
}

.side-curl-input {
  font-family: var(--fm-font-mono);
  font-size: 12px;
}

/* ---------- 项目工作区空态（未打开任何接口时） ---------- */
.workspace-empty {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 40px 24px 90px;
  text-align: center;
}

.empty-icon {
  width: 52px;
  height: 52px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  margin-bottom: 6px;
  border-radius: var(--glass-radius, var(--fm-radius-lg));
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 22px;
}

.empty-title {
  font-size: 18px;
  font-weight: 600;
  color: var(--fm-text);
}

.empty-desc {
  max-width: 420px;
  font-size: 12.5px;
  line-height: 1.7;
  color: var(--fm-muted);
}

.empty-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 12px;
}

.empty-caret {
  margin-left: 4px;
  font-size: 10px;
  opacity: 0.65;
}

.empty-stats {
  margin-top: 10px;
  font-family: var(--fm-font-mono);
  font-size: 11px;
  color: var(--fm-muted);
}

/* ---------- 顶栏图标按钮：把 10 个文字按钮收成主操作 + 图标组 ---------- */
.icon-wrap {
  display: inline-flex;
}

.right .icon-btn {
  width: 28px;
  height: 28px;
  padding: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--fm-text-2);
  border-color: transparent;
  background: transparent;
  transition: color 0.14s ease, background 0.14s ease, border-color 0.14s ease;
}

.right .icon-btn:not(:disabled):hover {
  color: var(--fm-primary);
  background: var(--fm-surface-alt);
  border-color: var(--fm-border);
}

/* 有非默认项的标记：不占位，只点一个小圆点 */
.icon-btn.has-badge {
  position: relative;
}

.icon-btn.has-badge::after {
  content: '';
  position: absolute;
  top: 4px;
  right: 4px;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--fm-primary);
}

/* 证书校验被关闭 = 不安全状态，必须一眼可见 */
.right .cert-btn.danger,
.right .cert-btn.danger:not(:disabled):hover {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
  border-color: var(--fm-danger);
}

.right .del-btn:not(:disabled):hover {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
  border-color: var(--fm-danger);
}

.topbar-sep {
  width: 1px;
  height: 18px;
  flex-shrink: 0;
  background: var(--fm-border);
}

.topbar {
  height: 46px;
  padding: 0 14px;
  background: var(--fm-surface);
  border-bottom: 1px solid var(--fm-border);
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.left,
.right {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.left {
  flex: 1;
  overflow: hidden;
}

.right {
  flex-shrink: 0;
}

.tabs-bar {
  display: flex;
  align-items: stretch;
  gap: 8px;
  height: 36px;
  padding: 0 10px;
  background: var(--fm-surface);
  border-bottom: 1px solid var(--fm-border);
  /* 双保险：即使滚动容器在 WebView2 里没有及时裁剪，也不能让标签压到右侧工具上 */
  overflow: hidden;
  contain: paint;
}

.tabs-scroll {
  display: flex;
  align-items: stretch;
  gap: 4px;
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  overflow-y: hidden;
  padding-top: 5px;
}

.tabs-scroll::-webkit-scrollbar {
  height: 4px;
}

.tabs-scroll::-webkit-scrollbar-thumb {
  border: none;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-border-strong);
}

.req-tab {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
  min-width: 118px;
  max-width: 220px;
  height: 27px;
  margin-bottom: 4px;
  padding: 0 8px 0 10px;
  border: none;
  border-radius: var(--fm-radius-sm);
  color: var(--fm-muted);
  font-size: 12px;
  white-space: nowrap;
  cursor: pointer;
  user-select: none;
  transition: background 0.15s ease, color 0.15s ease;
}

.req-tab:hover {
  background: var(--glass-btn-bg-hover, var(--fm-surface-alt));
  color: var(--fm-text-2);
}

.req-tab.active {
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-weight: 600;
  box-shadow: none;
}

.req-tab.active .tab-close {
  color: var(--fm-primary);
}

.tab-method {
  font-size: 9.5px;
  font-weight: 700;
  letter-spacing: 0.2px;
  flex-shrink: 0;
}

.tab-method.m-GET {
  color: var(--fm-success);
}

.tab-method.m-POST {
  color: var(--fm-warning);
}

.tab-method.m-PUT {
  color: var(--fm-primary);
}

.tab-method.m-PATCH {
  color: var(--fm-purple);
}

.tab-method.m-DELETE {
  color: var(--fm-danger);
}

.tab-method.m-HEAD,
.tab-method.m-OPTIONS {
  color: var(--fm-muted);
}

.tab-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-sm);
  font-size: 10px;
  color: var(--fm-muted);
}

.tab-close:hover {
  background: var(--fm-border);
  color: var(--fm-danger);
}

.tabs-tools {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
  padding-left: 8px;
  margin-left: -4px;
  background: var(--fm-surface);
}

.tabs-tools > * {
  flex-shrink: 0;
}

.tabs-count {
  font-size: 10px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.quick-open {
  width: 168px;
  flex: 0 0 168px;
  background: var(--fm-surface);
}

.back-btn {
  flex-shrink: 0;
  white-space: nowrap;
  color: var(--fm-text-2);
}

.divider {
  width: 1px;
  height: 16px;
  background: var(--fm-border-strong);
}

.name-input {
  width: clamp(200px, 32vw, 480px);
  max-width: 100%;
  min-width: 0;
  font-weight: 600;
  border-color: transparent;
  background: transparent;
  font-size: 14px;
  text-overflow: ellipsis;
}

.name-input:hover {
  border-color: var(--fm-border);
}

.crumb {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
}

.crumb-project {
  font-size: 11.5px;
  color: var(--fm-muted);
  max-width: 150px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.crumb-sep {
  font-size: 11px;
  color: var(--fm-border-strong);
}

.saved-hint {
  font-size: 10px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.saved-hint.is-dirty {
  color: var(--fm-warning);
}

.saved-hint.is-saving {
  color: var(--fm-primary);
}

.saved-hint.is-error {
  color: var(--fm-danger);
}

.stress-btn {
  color: var(--fm-warning);
  border-color: var(--fm-border-strong);
  background: var(--fm-warning-soft);
}

.stress-btn:hover {
  color: var(--fm-warning);
  border-color: var(--fm-warning);
  background: var(--fm-warning-soft);
}

.url-bar {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 10px 14px 4px;
  background: transparent;
  border-bottom: none;
}

/* 整条请求栏是一块统一的输入区：协议、方法、环境都不再各自套框 */
.request-bar {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 2px;
  height: 42px;
  padding: 4px;
  border: 1px solid var(--fm-border-control);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
  transition: border-color 0.16s ease, box-shadow 0.16s ease;
}

.request-bar:focus-within {
  border-color: var(--fm-primary);
  box-shadow: 0 0 0 3px var(--fm-primary-soft);
}

.method-select {
  width: 92px;
  flex-shrink: 0;
  font-weight: 700;
}

.proto-select {
  /* 必须容得下最长的 GraphQL，否则会截断成 HT… */
  width: 80px;
  flex-shrink: 0;
  font-size: 11.5px;
  font-weight: 600;
}

/* 协议是次要选择：字色压一档，让方法色与 URL 成为视觉焦点 */
.proto-select :deep(.ant-select-selection-item) {
  color: var(--fm-text-2);
  font-weight: 600;
}

.proto-select :deep(.ant-select-selector),
.method-select :deep(.ant-select-selector),
.env-select :deep(.ant-select-selector) {
  height: 32px !important;
  box-shadow: none !important;
  border-radius: var(--fm-radius-sm) !important;
  transition: background-color 0.14s ease;
}

/* 方法只保留字色（Postman / Apifox 的做法），不再垫一层彩色底框 */
.method-select.m-GET :deep(.ant-select-selection-item) {
  color: var(--fm-method-get, var(--fm-success));
}
.method-select.m-POST :deep(.ant-select-selection-item) {
  color: var(--fm-method-post, var(--fm-warning));
}
.method-select.m-PUT :deep(.ant-select-selection-item) {
  color: var(--fm-method-put, var(--fm-primary));
}
.method-select.m-PATCH :deep(.ant-select-selection-item) {
  color: var(--fm-method-patch, var(--fm-purple));
}
.method-select.m-DELETE :deep(.ant-select-selection-item) {
  color: var(--fm-method-delete, var(--fm-danger));
}

.bar-sep {
  width: 1px;
  height: 18px;
  flex-shrink: 0;
  margin: 0 2px;
  background: var(--fm-border);
}

.bar-sep.soft {
  opacity: 0.55;
}

.url-input {
  flex: 1;
  min-width: 0;
  font-size: 13px;
}

.url-input :deep(.ant-input) {
  height: 32px;
  padding-inline: 8px;
}

.env-select {
  width: 138px;
  flex-shrink: 0;
  font-size: 12px;
}

.env-select :deep(.ant-select-selection-item) {
  color: var(--fm-text-2);
}

.env-select :deep(.ant-select-selection-placeholder) {
  color: var(--fm-muted);
}

.env-gear {
  width: 28px;
  height: 28px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-sm);
  color: var(--fm-muted);
}

.env-gear:hover {
  color: var(--fm-text);
}

.send-btn {
  height: 32px;
  min-width: 74px;
  margin-left: 4px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-sm);
  font-weight: 600;
  border: none;
}

.stop-btn {
  height: 32px;
  margin-left: 2px;
  border-radius: var(--fm-radius-sm);
}

.url-tip {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 4px;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.faker-entry {
  font-size: 10.5px;
  color: var(--fm-primary);
  cursor: pointer;
}

.faker-count {
  color: var(--fm-primary);
}

.faker-panel {
  max-width: 260px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.faker-panel .faker-tag {
  margin-inline-end: 0;
  cursor: pointer;
}

.faker-hint {
  width: 100%;
  margin-top: 2px;
  font-size: 11px;
  color: var(--fm-muted);
}

.panes {
  position: relative;
  flex: 1 1 auto;
  /* 固定高度：请求 / 响应各自内部滚动，长 Body 不再把整页撑长 */
  height: clamp(380px, 60vh, 680px);
  min-height: 0;
  display: grid;
  /* 第一列宽度由 PaneDivider 写入 --split-first；默认等分（扣掉 10px 间距） */
  grid-template-columns: var(--split-first, calc(50% - 5px)) minmax(0, 1fr);
  gap: 10px;
  padding: 8px 14px 14px;
  overflow: hidden;
}

.req-pane,
.res-pane {
  min-width: 0;
  min-height: 0;
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border: 1px solid var(--fm-border);
  border-radius: var(--glass-radius, var(--fm-radius-lg));
  background: var(--fm-surface);
  box-shadow: none;
  transition: border-color 0.16s ease;
}

.req-pane:focus-within,
.res-pane:hover {
  border-color: var(--fm-border-strong);
}

.pane-head {
  height: 38px;
  flex-shrink: 0;
  padding: 0 12px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  background: transparent;
  border-bottom: 1px solid var(--fm-border);
}

.pane-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text);
}

.pane-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
}

.pane-dot.req {
  background: var(--fm-primary);
}

.pane-dot.res {
  background: var(--fm-success);
}

.pane-meta {
  font-size: 10.5px;
  color: var(--fm-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.tabs {
  padding: 0 14px 10px;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.tabs :deep(.ant-tabs-nav) {
  margin-bottom: 6px;
}

/* 细线页签：间距拉开、选中加粗，靠一条底线定位，不用方块底 */
.tabs :deep(.ant-tabs-nav-list) {
  gap: 12px;
}

.tabs :deep(.ant-tabs-tab) {
  padding: 8px 0;
  font-size: 11.5px;
  color: var(--fm-muted);
  transition: color 0.14s ease;
}

.tabs :deep(.ant-tabs-tab:hover) {
  color: var(--fm-text-2);
}

.tabs :deep(.ant-tabs-tab-active .ant-tabs-tab-btn) {
  color: var(--fm-primary);
  font-weight: 600;
}

.tabs :deep(.ant-tabs-ink-bar) {
  height: 2px;
}

.tabs :deep(.ant-tabs-content-holder) {
  flex: 1;
  min-height: 0;
  overflow: auto;
}

.tabs :deep(.ant-tabs-content),
.tabs :deep(.ant-tabs-tabpane) {
  height: 100%;
}

.tab-count {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 17px;
  height: 16px;
  padding: 0 5px;
  margin-left: 5px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
  font-size: 9.5px;
  font-weight: 600;
  line-height: 1;
}

.tab-count.off {
  opacity: 0.6;
}

.header-tools {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}

.preset-select {
  width: 280px;
}

.header-hint {
  font-size: 10px;
  color: var(--fm-muted);
}

/* ---------- 认证 ---------- */
.auth-tab {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.auth-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-width: 520px;
}

.oauth-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.auth-tip {
  font-size: 11px;
  color: var(--fm-muted);
}

/* ---------- multipart / binary / GraphQL ---------- */
.multipart {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 10px;
}

.multipart-head {
  display: grid;
  grid-template-columns: 20px 1fr 96px 1fr auto;
  align-items: center;
  gap: 8px;
  font-size: 11px;
  color: var(--fm-muted);
}

.multipart-head > span:nth-child(4) {
  display: none;
}

.multipart-row {
  display: grid;
  grid-template-columns: 20px 1fr 96px 1fr auto;
  align-items: center;
  gap: 8px;
}

.multipart-row .ant-input {
  width: 100%;
}

.multipart-kind {
  width: 96px;
}

.binary {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-top: 10px;
}

/* 说明文字较长，单独占一行，避免把输入框和按钮挤窄 */
.binary .header-hint {
  flex: 1 1 100%;
}

.binary .ant-input {
  flex: 1 1 0;
  min-width: 0;
}

.binary .ant-btn {
  flex: 0 0 auto;
}

.graphql {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 10px;
}

.gql-error {
  font-size: 11px;
  color: var(--fm-danger);
}

/* W3：GraphQL Schema 浏览器 */
.gql-schema-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.gql-schema-panel {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
}

.gql-schema-list {
  max-height: 240px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.gql-schema-type {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.gql-type-head {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
}

.gql-type-kind {
  font-size: 10px;
  padding: 0 4px;
  border-radius: var(--fm-radius-sm);
  color: var(--fm-primary);
  background: var(--fm-primary-soft);
}

.gql-field {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 1px 6px 1px 18px;
  font-size: 12px;
  cursor: pointer;
  border-radius: var(--fm-radius-sm);
}

.gql-field:hover {
  background: var(--fm-primary-soft);
}

.gql-field-type {
  font-size: 11px;
  color: var(--fm-text-3);
}

/* W3：实时调试面板 */
.realtime-pane {
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.realtime-body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}

.realtime-list {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 6px 12px;
  font-size: 12px;
}

.realtime-item {
  display: flex;
  gap: 8px;
  padding: 2px 0;
  border-bottom: 1px dashed var(--fm-border);
}

.realtime-item.t-error .rt-data {
  color: var(--fm-danger);
}

.realtime-item.t-reconnect .rt-data,
.realtime-item.t-notice .rt-data {
  color: var(--fm-text-3);
}

.rt-time {
  flex: 0 0 auto;
  font-size: 11px;
  color: var(--fm-text-3);
}

.rt-kind {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  gap: 4px;
}

.rt-tag {
  font-size: 10px;
  padding: 0 4px;
  border-radius: var(--fm-radius-sm);
  color: var(--fm-primary);
  background: var(--fm-primary-soft);
}

.rt-tag.sent {
  color: var(--fm-warning);
  background: var(--fm-warning-soft);
}

.rt-tag.sys {
  color: var(--fm-text-3);
  background: var(--fm-surface-alt);
}

.rt-event-name,
.rt-event-id {
  font-size: 11px;
  color: var(--fm-text-3);
}

.rt-data {
  flex: 1;
  min-width: 0;
  white-space: pre-wrap;
  word-break: break-all;
  user-select: text;
}

.realtime-send {
  display: flex;
  gap: 8px;
  padding: 8px 12px;
  border-top: 1px solid var(--fm-border);
}

.realtime-send .ant-input {
  flex: 1;
  height: 28px;
}

.rt-ping {
  width: 108px;
}

.cookie-hint {
  font-size: 12px;
  color: var(--fm-muted);
  line-height: 1.7;
  margin-bottom: 10px;
}

.cookie-actions {
  display: flex;
  gap: 8px;
  margin-bottom: 10px;
}

/* ---------- 响应对比 ---------- */
.diff-toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}

.diff-select {
  flex: 1;
  min-width: 200px;
}

.diff-stat {
  display: flex;
  gap: 8px;
  font-size: 11.5px;
  font-family: var(--fm-mono, ui-monospace, monospace);
}

.diff-stat .add {
  color: var(--fm-success);
}

.diff-stat .del {
  color: var(--fm-danger);
}

.diff-input {
  margin-bottom: 10px;
  font-size: 12px;
}

.diff-view {
  max-height: 460px;
  overflow: auto;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
}

.diff-pre {
  margin: 0;
  padding: 8px 0;
  font-size: 11.5px;
  line-height: 1.55;
}

.diff-line {
  display: block;
  padding: 0 10px;
  white-space: pre-wrap;
  word-break: break-all;
  color: var(--fm-text-2);
}

.diff-line.add {
  background: color-mix(in srgb, var(--fm-success) 14%, transparent);
  color: var(--fm-success);
}

.diff-line.del {
  background: color-mix(in srgb, var(--fm-danger) 14%, transparent);
  color: var(--fm-danger);
}

.diff-empty {
  padding: 22px;
  text-align: center;
  font-size: 12px;
  color: var(--fm-muted);
}

.tab-body {
  padding: 4px 0 8px;
}

.body-tab {
  height: 100%;
  display: flex;
  flex-direction: column;
  padding-bottom: 0;
}

.body-head {
  display: flex;
  align-items: center;
  gap: 8px 10px;
  flex-wrap: wrap;
  margin: 6px 0 10px;
}

.body-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  margin-left: auto;
}

.body-json-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 22px;
  padding: 0 7px;
  border: none;
  border-radius: var(--fm-radius-sm);
  background: var(--glass-btn-bg-hover, var(--fm-surface-alt));
  color: var(--fm-muted);
  font-family: inherit;
  font-size: 11px;
  line-height: 1;
  white-space: nowrap;
}

.body-json-chip.is-valid {
  color: var(--fm-success);
  background: var(--fm-success-soft);
}

.body-json-chip.is-loose {
  color: var(--fm-warning);
  background: var(--fm-warning-soft);
  cursor: pointer;
}

.body-json-chip.is-invalid {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
  cursor: pointer;
}

.body-json-chip.is-loose:hover,
.body-json-chip.is-invalid:hover {
  border-color: currentColor;
}

.body-json-dot {
  width: 6px;
  height: 6px;
  flex: none;
  border-radius: var(--fm-radius-pill);
  background: currentColor;
}

.body-json-alert {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  margin: -4px 0 8px;
  padding: 5px 10px;
  border-left: 2px solid var(--fm-warning);
  border-radius: 0 var(--fm-radius-sm) var(--fm-radius-sm) 0;
  background: var(--fm-warning-soft);
  color: var(--fm-text-2);
  font-size: 11px;
  line-height: 1.6;
}

.body-json-alert.invalid {
  border-left-color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.body-json-alert > .anticon {
  flex: none;
  color: var(--fm-warning);
}

.body-json-alert.invalid > .anticon {
  color: var(--fm-danger);
}

.body-json-alert .ant-btn-link {
  height: auto;
  padding: 0 2px;
  font-size: 11px;
}

.body-json-error-text {
  flex: 1 1 220px;
  min-width: 0;
  word-break: break-word;
}

.body-size {
  flex-shrink: 0;
  white-space: nowrap;
  font-size: 10px;
  color: var(--fm-muted);
}

.body-size.warn {
  color: var(--fm-warning);
}

.body-size.blocked {
  color: var(--fm-danger);
  font-weight: 600;
}

/* 体积超过建议值时的说明条：只在超阈值时出现，不占常驻空间 */
.body-alert {
  margin: 0 0 8px;
  padding: 6px 10px;
  font-size: 11px;
  line-height: 1.6;
  color: var(--fm-text-2);
  border-left: 2px solid var(--fm-warning);
  border-radius: 0 6px 6px 0;
  background: var(--fm-warning-soft);
}

.body-alert.blocked {
  border-left-color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.replace-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin: -4px 0 8px;
  padding: 6px 8px;
  border: 1px dashed var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
}

.replace-find {
  width: 220px;
}

.replace-with {
  width: 260px;
}

.replace-count {
  font-size: 11px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.body-input {
  font-size: 12px;
  line-height: 1.7;
}

.script-label {
  font-size: 11px;
  color: var(--fm-muted);
  margin: 10px 0 6px;
}

.script-label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.script-example {
  width: 118px;
  flex: none;
}

.script-input {
  font-size: 11.5px;
  line-height: 1.65;
}

.script-hint {
  margin-top: 10px;
  padding: 9px 11px;
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
  font-size: 10.5px;
  line-height: 1.8;
  color: var(--fm-muted);
}

.script-hint code {
  padding: 1px 4px;
  margin: 0 1px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface);
  color: var(--fm-text-2);
  font-size: 10px;
}

.assert-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-left: 10px;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--fm-success-soft);
  color: var(--fm-success);
  font-size: 10px;
  font-weight: 600;
}

.assert-pill.bad {
  background: var(--fm-danger-soft);
  color: var(--fm-danger);
}

.tab-count.ok {
  background: var(--fm-success-soft);
  color: var(--fm-success);
}

.tab-count.bad {
  background: var(--fm-danger-soft);
  color: var(--fm-danger);
}

/* ---------- 脚本输出 ---------- */
.test-panel {
  height: 100%;
  box-sizing: border-box;
  padding: 10px 14px 14px;
  overflow: auto;
  font-size: 11.5px;
}

.res-head .assert-pill {
  margin-left: 0;
}

.assert-pill.clickable {
  border: none;
  cursor: pointer;
  font-family: inherit;
}

.script-log-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 20px;
  padding: 0 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
  color: var(--fm-text-2);
  font-size: 10px;
  font-weight: 600;
  cursor: pointer;
  transition: border-color var(--fm-dur-fast) var(--fm-ease);
}

.script-log-pill:hover {
  border-color: var(--fm-border-strong);
  color: var(--fm-text);
}

.script-log-pill.warn {
  color: var(--fm-warning);
  background: var(--fm-warning-soft);
  border-color: transparent;
}

.script-log-pill.bad {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
  border-color: transparent;
}

.standby-script {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.standby-script-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
}

.standby-script-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.standby-script-hint {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.res-head {
  height: 38px;
  flex-shrink: 0;
  padding: 0 12px;
  display: flex;
  align-items: center;
  gap: 10px;
  background: transparent;
  border-bottom: 1px solid var(--fm-border);
  overflow: hidden;
}

/* 指标与操作按钮必须保持单行；空间不够时只压缩来源标签 */
.res-head > * {
  flex-shrink: 0;
}

.res-head > .proto-pill.run-source {
  flex-shrink: 1;
  min-width: 0;
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.res-head .status-pill,
.res-head .meta,
.res-head .assert-pill,
.res-head .proto-pill {
  white-space: nowrap;
}

.status-pill {
  padding: 1px 8px;
  border-radius: var(--fm-radius-sm);
  font-size: 11.5px;
  font-weight: 700;
}

.status-pill.ok {
  color: var(--fm-success);
  background: var(--fm-success-soft);
}

.status-pill.bad {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.res-spacer {
  flex: 1;
}

.res-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}

.view-toggle :deep(.ant-radio-button-wrapper) {
  font-size: 10.5px;
  padding: 0 9px;
}

/* 指标分组：状态/耗时/大小/协议一组，异常与重试/断言另一组，组间一条竖线 */
.meta-group {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.res-head > .meta-group-flags {
  padding-left: 10px;
  border-left: 1px solid var(--fm-border-strong);
}

.meta-divider {
  width: 1px;
  height: 12px;
  background: var(--fm-border-strong);
}

.meta {
  font-size: 11px;
  color: var(--fm-muted);
}

.res-standby {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.res-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 40px 20px;
}

.res-empty-icon {
  width: 48px;
  height: 48px;
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
  font-size: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  margin-bottom: 12px;
}

.res-empty-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.res-empty-desc {
  margin-top: 4px;
  font-size: 11px;
  color: var(--fm-muted);
}

.res-entity-fallback {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 12px 14px;
}

.res-entity-title {
  margin-bottom: 10px;
  font-size: 12px;
  color: var(--fm-muted);
}

.res-tabs {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.res-body-wrap {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

/* HTML 预览：iframe 自己撑满 Body 区，页面背景由响应自己决定 */
.html-preview-note {
  flex-shrink: 0;
  padding: 5px 14px;
  font-size: 11px;
  color: var(--fm-muted);
  border-bottom: 1px dashed var(--fm-border);
}

.html-preview-frame {
  flex: 1;
  min-height: 0;
  width: 100%;
  border: 0;
  display: block;
}

.truncate-hint {
  padding: 6px 14px;
  font-size: 11px;
  color: var(--fm-warning);
}

.res-header-pane {
  height: 100%;
  min-height: 0;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
}

.res-header-tools {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 14px 8px;
}

.res-header-filter {
  width: 220px;
}

.res-header-count {
  margin-left: auto;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.res-header-copy {
  font-size: 11px;
  color: var(--fm-primary);
  cursor: pointer;
  white-space: nowrap;
}

.res-header-copy:hover {
  text-decoration: underline;
}

.res-header-list {
  height: auto;
  flex: 1;
  min-height: 0;
  box-sizing: border-box;
  padding: 4px 0 10px;
  overflow: auto;
}

.res-header-row {
  display: flex;
  gap: 14px;
  padding: 7px 14px;
  border-bottom: 1px dashed var(--fm-border);
  font-size: 11px;
}

.hk {
  width: 200px;
  flex-shrink: 0;
  color: var(--fm-text-2);
}

.hv {
  flex: 1;
  word-break: break-all;
  color: var(--fm-muted);
}

/* ---------- 实际请求（发送前预览） ---------- */
.sent-panel {
  height: 100%;
  min-height: 0;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 10px 14px 12px;
  overflow: auto;
}

.sent-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
  flex-shrink: 0;
  min-height: 0;
}

.sent-block-grow {
  flex: 1 1 auto;
  min-height: 140px;
}

.sent-row-head {
  display: flex;
  align-items: center;
  gap: 10px;
}

.sent-label {
  font-size: 11px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.sent-label em {
  margin-left: 4px;
  font-style: normal;
  font-weight: 600;
  color: var(--fm-text-2);
}

.sent-spacer {
  flex: 1;
}

.sent-copy {
  font-size: 11px;
  color: var(--fm-primary);
  cursor: pointer;
  white-space: nowrap;
}

.sent-copy:hover {
  text-decoration: underline;
}

.sent-line {
  display: flex;
  align-items: baseline;
  gap: 6px;
  padding: 8px 10px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
  font-size: 11.5px;
  word-break: break-all;
}

.sent-method {
  flex-shrink: 0;
  font-weight: 700;
}

.sent-method.m-GET {
  color: var(--fm-success);
}
.sent-method.m-POST {
  color: var(--fm-warning);
}
.sent-method.m-PUT {
  color: var(--fm-primary);
}
.sent-method.m-PATCH {
  color: var(--fm-purple);
}
.sent-method.m-DELETE {
  color: var(--fm-danger);
}

.sent-url {
  flex: 1;
  min-width: 0;
  color: var(--fm-text);
}

.sent-dot {
  color: var(--fm-muted);
}

.sent-hint-inline {
  color: var(--fm-muted);
  font-style: italic;
}

.sent-filter {
  width: 150px;
  margin-left: auto;
}

.sent-header-list {
  height: auto;
  flex: 1;
  min-height: 0;
  padding: 0;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
}

.sent-src {
  flex-shrink: 0;
  width: 52px;
  text-align: right;
  font-size: 9.5px;
  color: var(--fm-muted);
}

.sent-src.s-auth {
  color: var(--fm-primary);
}

.sent-src.s-auto {
  color: var(--fm-warning);
}

.sent-warn {
  flex-shrink: 0;
  padding: 7px 10px;
  border: 1px solid var(--fm-warning);
  border-left-width: 3px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-warning-soft);
  color: var(--fm-warning);
  font-size: 11px;
  line-height: 1.6;
}

.sent-warn-list {
  margin-left: 4px;
  font-weight: 600;
}

.sent-note {
  flex-shrink: 0;
  font-size: 10.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

/* ---------- 运行历史 ---------- */
.runs-panel {
  flex: 0 0 auto;
  display: flex;
  flex-direction: column;
  background: var(--fm-surface);
}

.runs-head {
  position: sticky;
  top: 0;
  z-index: 3;
  height: 34px;
  flex-shrink: 0;
  padding: 0 14px;
  display: flex;
  align-items: center;
  gap: 12px;
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
  border-top: 1px solid var(--fm-border);
}

.runs-toggle {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0;
  border: none;
  background: transparent;
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text-2);
  cursor: pointer;
}

.runs-count {
  min-width: 18px;
  padding: 0 5px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-border);
  color: var(--fm-text-2);
  font-size: 10px;
  line-height: 16px;
  text-align: center;
}

.runs-hint {
  flex: 1;
  font-size: 10px;
  color: var(--fm-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.runs-actions {
  display: flex;
  align-items: center;
  gap: 10px;
}

.runs-clear {
  font-size: 11px;
  color: var(--fm-danger);
}

/* 列表随页面滚动，不再有独立滚动条 */
.runs-body {
  flex: 1;
  padding-bottom: 6px;
}

.runs-pager {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 14px;
  border-top: 1px solid var(--fm-border);
  background: var(--fm-surface);
}

.runs-pager-info {
  font-size: 11px;
  color: var(--fm-muted);
}

.runs-empty {
  padding: 14px;
  font-size: 11px;
  color: var(--fm-muted);
}

.run-row {
  display: grid;
  grid-template-columns: 132px 58px 52px 66px 64px minmax(0, 1fr) 18px;
  align-items: center;
  gap: 8px;
  padding: 5px 14px;
  border-bottom: 1px solid var(--fm-border);
  font-size: 11px;
  color: var(--fm-text-2);
  cursor: pointer;
}

.run-row:hover {
  background: var(--fm-surface-alt);
}

.run-row.active {
  background: var(--fm-primary-soft);
}

.run-row-head {
  position: sticky;
  top: 34px;
  z-index: 2;
  background: var(--fm-surface);
  color: var(--fm-muted);
  font-size: 10px;
  cursor: default;
  border-bottom: 1px solid var(--fm-border);
}

.run-row-head:hover {
  background: var(--fm-surface);
}

.run-time,
.run-dur,
.run-size {
  color: var(--fm-muted);
}

.run-method {
  font-weight: 700;
  color: var(--fm-primary);
}

.run-status {
  font-weight: 700;
}

.run-url {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--fm-text-2);
}

.run-caret {
  color: var(--fm-muted);
  transition: transform 0.15s ease;
  display: inline-block;
}

.run-caret.open {
  transform: rotate(90deg);
}

.run-detail {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 14px;
  padding: 10px 14px 14px;
  background: var(--fm-code-bg);
  border-bottom: 1px solid var(--fm-border);
}

.run-col {
  min-width: 0;
}

.run-col-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
  font-size: 11px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.run-col-status {
  font-weight: 700;
}

.run-col-meta {
  margin-left: auto;
  font-size: 10px;
  color: var(--fm-muted);
  font-weight: 400;
}

.run-line {
  display: flex;
  gap: 8px;
  padding: 3px 0;
  font-size: 11px;
}

.rk {
  width: 132px;
  flex-shrink: 0;
  color: var(--fm-muted);
  word-break: break-all;
}

.rv {
  flex: 1;
  color: var(--fm-text-2);
  word-break: break-all;
}

.run-block {
  margin-top: 6px;
}

.run-pre {
  margin: 0;
  padding: 8px 10px;
  max-height: 200px;
  overflow: auto;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  font-size: 11px;
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-all;
  color: var(--fm-text-2);
}

.run-error {
  padding: 6px 8px;
  background: var(--fm-danger-soft);
  border-radius: var(--fm-radius-sm);
  font-size: 11px;
  color: var(--fm-danger);
  word-break: break-all;
}

/* 中等宽度：响应头指标与操作拆成两行，避免右侧按钮被裁掉；
   顶栏窄了就收起项目面包屑，把空间留给请求名称 */
@media (max-width: 1450px) {
  .res-head {
    flex-wrap: wrap;
    height: auto;
    min-height: 40px;
    padding: 5px 14px;
    row-gap: 2px;
  }

  .res-head .res-spacer {
    flex: 1 0 100%;
    height: 0;
  }

  .res-actions {
    margin-left: auto;
    padding-bottom: 3px;
  }

  .crumb-project,
  .crumb-sep {
    display: none;
  }
}

/* 再窄一档就收起自动保存文案，把顶栏空间留给请求名称 */
@media (max-width: 1300px) {
  .saved-hint {
    display: none;
  }

  /* URL 条右侧的快捷键说明是辅助信息，窄窗口下让位给输入框 */
  .url-hint {
    display: none;
  }
}

@media (max-width: 1100px) {
  .panes {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) minmax(0, 1fr);
    /* 单列时请求与响应上下叠放，各自固定一半高度、内部滚动 */
    height: clamp(600px, 82vh, 940px);
    min-height: 0;
    overflow: hidden;
  }

  /* 上下叠放时左右拖拽无意义，隐藏分隔条 */
  .panes :deep(.pane-divider) {
    display: none;
  }

  .req-pane,
  .res-pane {
    min-height: 240px;
  }

  .run-row {
    grid-template-columns: 120px 54px 46px 58px minmax(0, 1fr) 16px;
  }

  .run-row > :nth-child(5) {
    display: none;
  }
}

@media (max-width: 860px) {
  .topbar {
    height: auto;
    min-height: 48px;
    padding: 6px 12px;
    flex-wrap: wrap;
    gap: 8px;
  }

  .left {
    flex: 1 1 100%;
    min-width: 0;
  }

  .name-input {
    width: 100%;
    flex: 1;
  }

  .right {
    flex-wrap: wrap;
  }

  .url-bar {
    flex-wrap: wrap;
    padding: 8px 12px;
    gap: 8px;
  }

  .method-select {
    width: 92px;
  }

  .url-input {
    flex: 1 1 100%;
    order: -1;
  }

  .env-select {
    width: 148px;
  }

  .panes {
    padding: 8px 10px;
  }

  .tabs {
    padding: 0 10px;
  }

  .preset-select {
    width: 100%;
  }

  .header-tools {
    flex-wrap: wrap;
  }

  .runs-hint {
    display: none;
  }

  .run-detail {
    grid-template-columns: minmax(0, 1fr);
  }

  .run-row {
    grid-template-columns: 108px 50px 42px minmax(0, 1fr) 16px;
    gap: 6px;
  }

  .run-row > :nth-child(4),
  .run-row > :nth-child(5) {
    display: none;
  }
}

/* 窄窗口：请求 / 响应各占一半视口，避免 125%~200% 缩放下页面被撑爆 */
@media (max-width: 1023px) {
  .panes {
    height: calc(100vh - 168px);
    min-height: 380px;
    padding: 8px 10px 10px;
    gap: 8px;
  }

  .req-pane,
  .res-pane {
    min-height: 170px;
  }

  .topbar {
    padding: 0 10px;
  }

  .request-bar {
    padding: 0 10px;
  }
}

/* ---------- 代码片段抽屉 ---------- */
.code-hint {
  font-size: 11.5px;
  line-height: 1.75;
  color: var(--fm-muted);
  padding: 10px 12px;
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
  border: 1px dashed var(--fm-border-strong);
  margin-bottom: 14px;
}

.code-tabs {
  margin-bottom: 12px;
}

.code-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
}

.code-file {
  margin-left: auto;
  font-size: 11px;
  color: var(--fm-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.code-edited-badge {
  flex-shrink: 0;
  padding: 1px 7px;
  border-radius: 999px;
  font-size: 10.5px;
  line-height: 16px;
  color: var(--fm-warning);
  background: var(--fm-warning-soft);
  border: 1px solid color-mix(in srgb, var(--fm-warning) 30%, transparent);
  cursor: help;
}

.code-block {
  margin: 0;
  padding: 14px 16px;
  border-radius: var(--fm-radius);
  border: 1px solid var(--fm-border);
  background: var(--fm-surface-alt);
  font-size: 11.5px;
  line-height: 1.75;
  white-space: pre-wrap;
  word-break: break-all;
  color: var(--fm-text-2);
  max-height: calc(100vh - 280px);
  overflow: auto;
}

.code-textarea {
  display: block;
  width: 100%;
  height: auto;
  min-height: 240px;
  max-height: calc(100vh - 300px);
  resize: none;
  outline: none;
  tab-size: 2;
  transition: border-color 0.16s ease, box-shadow 0.16s ease, background 0.16s ease;
  background: var(--fm-surface);
  border-style: dashed;
}

.code-textarea:focus {
  border-color: var(--fm-primary);
  border-style: solid;
  background: var(--fm-surface);
}

/* ---------- v1.0.8：发送选项 / 停止按钮 / 协议徽标 ---------- */
.send-opt-panel {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 2px;
}

.send-opt-title {
  font-weight: 600;
  font-size: 13px;
}

.send-opt-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.send-opt-label {
  font-size: 12px;
  color: var(--fm-text-2);
  min-width: 56px;
}

.send-opt-hint {
  font-size: 11px;
  line-height: 1.5;
  color: var(--fm-text-3);
}

.send-opt-hint.inline {
  margin-left: 0;
}

.send-opt-hint code {
  font-size: 11px;
  padding: 0 3px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
}

.send-opt-warn {
  font-size: 11px;
  line-height: 1.5;
  color: var(--fm-warning);
}

.stop-btn {
  margin-left: 6px;
}

.proto-pill {
  margin-left: 6px;
  padding: 0 6px;
  height: 18px;
  line-height: 18px;
  font-size: 11px;
  border-radius: var(--fm-radius-sm);
  color: var(--fm-text-2);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
}

.proto-pill.warn {
  color: var(--fm-warning);
  border-color: var(--fm-warning);
  background: var(--fm-warning-soft);
}

.proto-pill.retry {
  color: var(--fm-primary);
  border-color: var(--fm-primary);
  background: var(--fm-primary-soft);
}

.proto-pill.run-source {
  color: var(--fm-purple);
  border-color: var(--fm-purple);
  background: var(--fm-purple-soft);
}

/* ---------- v1.0.8：二进制响应 ---------- */
.binary-body {
  display: flex;
  gap: 18px;
  align-items: flex-start;
  padding: 18px 16px;
}

.binary-preview {
  flex: 0 0 auto;
  max-width: 46%;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  overflow: hidden;
  background: repeating-conic-gradient(
      color-mix(in srgb, var(--fm-border-strong) 12%, transparent) 0% 25%,
      transparent 0% 50%
    )
    50% / 16px 16px;
}

.binary-preview img {
  display: block;
  max-width: 100%;
  max-height: 320px;
  object-fit: contain;
}

.binary-icon {
  flex: 0 0 auto;
  width: 96px;
  height: 96px;
  border-radius: var(--fm-radius);
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 700;
  letter-spacing: 1px;
  color: var(--fm-text-3);
  background: var(--fm-surface-alt);
  border: 1px dashed var(--fm-border);
}

.binary-meta {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.binary-title {
  font-size: 14px;
  font-weight: 600;
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.binary-size {
  font-size: 12px;
  font-weight: 400;
  color: var(--fm-text-3);
}

.binary-desc {
  font-size: 12px;
  line-height: 1.6;
  color: var(--fm-text-2);
}

.binary-desc.bad {
  color: var(--fm-danger);
}

.binary-path {
  font-size: 11px;
  color: var(--fm-text-3);
  word-break: break-all;
  padding: 6px 8px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
}

.binary-actions {
  display: flex;
  gap: 8px;
  margin-top: 4px;
}

/* ---------- v1.0.8：计时瀑布 ---------- */
.timing-panel {
  padding: 14px 16px 18px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.timing-total {
  display: flex;
  align-items: baseline;
  gap: 10px;
}

.timing-total-label {
  font-size: 12px;
  color: var(--fm-text-3);
}

.timing-total-value {
  font-size: 18px;
  font-weight: 600;
}

.waterfall {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.wf-row {
  display: grid;
  grid-template-columns: 96px 1fr 88px;
  align-items: center;
  gap: 10px;
}

.wf-label {
  font-size: 12px;
  color: var(--fm-text-2);
  text-align: right;
}

.wf-track {
  position: relative;
  height: 16px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  overflow: hidden;
}

.wf-bar {
  position: absolute;
  top: 0;
  height: 100%;
  border-radius: var(--fm-radius-sm);
  min-width: 2px;
  transition: width 0.2s ease;
}

.wf-value {
  font-size: 11px;
  color: var(--fm-text-2);
  text-align: right;
}

.timing-notes {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 10px;
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
}

.timing-note {
  font-size: 11px;
  line-height: 1.6;
  color: var(--fm-text-3);
}

.timing-block {
  display: flex;
  flex-direction: column;
  gap: 4px;
  border-top: 1px solid var(--fm-border);
  padding-top: 10px;
}

.timing-block-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.hop-row {
  display: grid;
  grid-template-columns: 28px 52px 140px 1fr 76px;
  align-items: center;
  gap: 8px;
  font-size: 11px;
  padding: 3px 0;
}

.hop-index {
  color: var(--fm-text-3);
}

.hop-status {
  font-weight: 600;
  color: var(--fm-success);
}

.hop-status.bad {
  color: var(--fm-danger);
}

.hop-host {
  color: var(--fm-text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.hop-loc {
  color: var(--fm-text-3);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.hop-ms {
  text-align: right;
  color: var(--fm-text-2);
}

.ignored-headers {
  margin-top: 10px;
  padding: 10px 12px;
  border-radius: var(--fm-radius);
  background: var(--fm-warning-soft);
  border: 1px solid var(--fm-warning);
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.ignored-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-warning);
}

.ignored-list {
  font-size: 11px;
  color: var(--fm-warning);
  word-break: break-all;
}

.ignored-hint {
  font-size: 11px;
  line-height: 1.6;
  color: var(--fm-text-3);
}
</style>
