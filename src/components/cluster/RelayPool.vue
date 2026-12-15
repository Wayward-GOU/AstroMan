<script setup lang="ts">
/**
 * 公网设备池（P3）
 *
 * 设备通过公网中转服务登记到同一组织：连接卡负责建连，登记票据用于发放加入凭证，
 * 设备池展示中转侧设备的心跳与负载。连接成功后每 2 秒刷新一次状态和设备池。
 */
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { message } from 'ant-design-vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import * as api from '@/api'
import { buildRelayJoin } from '@/utils/relayJoin'
import { copyToClipboard } from '@/utils/clipboard'
import type {
  ClusterMasterSnapshot,
  RelayEvent,
  RelayInviteOutcome,
  RelayJobInfo,
  RelayPoolDevice,
  RelayTaskCode,
  RelaySettingsView,
  RelayState,
  RelayStatus,
  RelayTicket,
} from '@/types/cluster'

/** 中转地址与隧道端口记在本地，组织密钥加密保存在应用设置里 */
const RELAY_URL_KEY = 'astroman:cluster-relay-url'
const RELAY_TUNNEL_KEY = 'astroman:cluster-relay-tunnel'
const POLL_MS = 2000
const AUTO_RETRY_MS = 8000

const STATE_TEXT: Record<RelayState, string> = {
  disconnected: '未连接',
  connecting: '连接中',
  connected: '已连接',
  error: '错误',
}

const STATE_TONE: Record<RelayState, string> = {
  disconnected: '',
  connecting: 'info',
  connected: 'ok',
  error: 'bad',
}

/* ---------- A. 中转连接 ---------- */

const relayUrl = ref(localStorage.getItem(RELAY_URL_KEY) ?? '')
const orgKey = ref('')
const fingerprint = ref('')
const tlsEnabled = ref(true)
const tunnelPort = ref(Number(localStorage.getItem(RELAY_TUNNEL_KEY) ?? 8443) || 8443)

const status = ref<RelayStatus | null>(null)
const statusLoading = ref(false)
const connecting = ref(false)
const disconnecting = ref(false)
/** 已保存的 relay 配置（组织密钥只返回是否保存） */
const savedSettings = ref<RelaySettingsView | null>(null)
const autoConnectEnabled = ref(true)
/** 用户主动断开后暂停自动重连，避免"断开又连上" */
let manualDisconnect = false
let lastAutoAttempt = 0
let autoBusy = false

const relayState = computed<RelayState>(() => status.value?.state ?? 'disconnected')
const connected = computed(() => relayState.value === 'connected')
const stateText = computed(() => STATE_TEXT[relayState.value])
const stateTone = computed(() => STATE_TONE[relayState.value])
/** 建连 / 已连接期间锁定地址与组织密钥，避免改了不生效 */
const formLocked = computed(() => connected.value || connecting.value || disconnecting.value)

/* ---------- B. 登记票据 ---------- */

const tickets = ref<RelayTicket[]>([])
const ticketsLoading = ref(false)
const ticketCreating = ref(false)
const ticketForm = reactive({ count: 5, ttlHours: 24, maxUses: 1 })
/** ticketId → 明文：只保留本页生成出来的那一次，刷新后后端也不会再返回 */
const plainTickets = ref<Record<string, string>>({})
const freshIds = ref<string[]>([])
const nowTick = ref(Date.now())

const ticketRows = computed(() =>
  tickets.value.map((item) => ({
    ...item,
    plain: plainTickets.value[item.ticketId] ?? null,
    fresh: freshIds.value.includes(item.ticketId),
    ...ticketView(item),
  })),
)

/* ---------- C. 设备池 ---------- */

const devices = ref<RelayPoolDevice[]>([])
const poolLoading = ref(false)
const poolState = ref<'all' | 'idle' | 'busy' | 'offline'>('all')
const labelKeyword = ref('')

const poolRows = computed(() => {
  const keyword = labelKeyword.value.trim().toLowerCase()
  return devices.value.filter((device) => {
    if (poolState.value === 'offline') {
      if (device.online && device.state !== 'offline') return false
    } else if (poolState.value !== 'all' && device.state !== poolState.value) {
      return false
    }
    if (keyword && !device.labels.some((label) => label.toLowerCase().includes(keyword))) {
      return false
    }
    return true
  })
})

const POOL_STATE_OPTIONS = [
  { value: 'all', label: '全部' },
  { value: 'idle', label: 'idle' },
  { value: 'busy', label: 'busy' },
  { value: 'offline', label: 'offline' },
]

const TICKET_COLUMNS = [
  { title: '票据 ID', key: 'ticketId', width: 280 },
  { title: '可用次数', key: 'maxUses', width: 90, align: 'right' as const },
  { title: '已用', key: 'used', width: 80, align: 'right' as const },
  { title: '过期时间', key: 'expiresAt', width: 170 },
  { title: '状态', key: 'status', width: 90 },
  { title: '操作', key: 'action', width: 200 },
]

/* ---------- D. 公网任务（主控） ---------- */

const masterSessions = ref<ClusterMasterSnapshot[]>([])
const sessionsLoading = ref(false)
const selectedLocalJob = ref<number | null>(null)
const selectedJobId = ref<string | null>(null)
const jobDuration = ref(60)
const jobCreating = ref(false)
const inviteBusy = ref('')
const selectedDevices = ref<string[]>([])

const pairingSessions = computed(() =>
  masterSessions.value.filter((item) => item.status === 'pairing'),
)
const relayJobs = computed<RelayJobInfo[]>(() => status.value?.jobs ?? [])
const selectedJob = computed(
  () => relayJobs.value.find((item) => item.relayJobId === selectedJobId.value) ?? null,
)
const selectedLocalSnapshot = computed(
  () => masterSessions.value.find((item) => item.jobId === selectedJob.value?.localJobId) ?? null,
)

/** 设备是否可以被邀请：在线、允许邀请且不在别的任务里 */
function invitable(device: RelayPoolDevice): boolean {
  return (
    device.online &&
    device.allowInvite &&
    device.state !== 'busy' &&
    device.state !== 'running' &&
    !device.currentJobId
  )
}

const invitableIds = computed(() =>
  poolRows.value.filter((device) => invitable(device)).map((device) => device.deviceId),
)

const rowSelection = computed(() => ({
  selectedRowKeys: selectedDevices.value,
  onChange: (keys: (string | number)[]) => {
    selectedDevices.value = keys.map(String)
  },
  getCheckboxProps: (record: RelayPoolDevice) => ({ disabled: !invitable(record) }),
}))

const POOL_COLUMNS = [
  { title: '设备名 / ID', key: 'device', width: 220 },
  { title: '标签', key: 'labels', width: 160 },
  { title: '系统 / 架构', key: 'platform', width: 150 },
  { title: '核数 / 内存', key: 'capacity', width: 110 },
  { title: '并发预算', key: 'budget', width: 100, align: 'right' as const },
  { title: '状态', key: 'state', width: 100 },
  { title: '允许邀请', key: 'allowInvite', width: 96 },
  { title: '当前任务', key: 'currentJobId', width: 130 },
  { title: 'CPU / 内存', key: 'host', width: 150 },
  { title: '最近心跳', key: 'lastSeen', width: 170 },
  { title: 'RTT', key: 'rtt', width: 90, align: 'right' as const },
  { title: '版本', key: 'version', width: 100 },
  { title: '操作', key: 'action', width: 90 },
]

/* ---------- 工具 ---------- */

/** 本地可读时间 */
function fmtTime(ms: number | null | undefined): string {
  if (!ms) return '—'
  const date = new Date(ms)
  if (Number.isNaN(date.getTime())) return '—'
  return date.toLocaleString('zh-CN', { hour12: false })
}

function fmtInt(value: number | null | undefined): string {
  if (value === null || value === undefined) return '—'
  return String(Math.round(value))
}

/** 票据状态：撤销 / 过期 / 用尽 / 有效 */
function ticketView(item: RelayTicket): { text: string; color: string } {
  if (item.revoked) return { text: '已撤销', color: 'default' }
  if (item.expiresAt <= nowTick.value) return { text: '已过期', color: 'red' }
  if (item.used >= item.maxUses) return { text: '已用尽', color: 'orange' }
  return { text: '有效', color: 'green' }
}

const DEVICE_STATE_TEXT: Record<string, string> = {
  idle: '空闲',
  busy: '忙碌',
  running: '压测中',
  consent_pending: '待确认',
  invited: '已接受',
  offline: '离线',
}

function deviceStateText(device: RelayPoolDevice): string {
  if (!device.online) return '离线'
  return DEVICE_STATE_TEXT[device.state] ?? device.state
}

function deviceStateColor(device: RelayPoolDevice): string {
  if (!device.online) return 'red'
  if (device.state === 'busy' || device.state === 'running' || device.state === 'consent_pending') {
    return 'orange'
  }
  if (device.state === 'invited') return 'blue'
  if (device.state === 'idle') return 'green'
  return 'default'
}

function hostText(device: RelayPoolDevice): string {
  if (!device.host) return '—'
  const cpu = device.host.cpuPct
  const mem = device.host.memUsedMb
  if (cpu === undefined && mem === undefined) return '—'
  const cpuText = cpu === undefined ? '—' : `${cpu.toFixed(0)}%`
  const memText = mem === undefined ? '—' : `${Math.round(mem)} MB`
  return `${cpuText} / ${memText}`
}

function ticketRowClass(record: { fresh?: boolean }): string {
  return record.fresh ? 'ticket-fresh' : ''
}

/** 客户端一键加入串：中转地址 + 组织 + 一次性票据 + 指纹 / 隧道端口 */
function joinString(plain: string): string {
  return buildRelayJoin({
    url: relayUrl.value,
    orgId: status.value?.orgId ?? '',
    ticket: plain,
    fingerprint: fingerprint.value,
    tunnelPort: Number(tunnelPort.value) || 8443,
  })
}

async function copyJoinString(plain: string | null) {
  if (!plain) return
  if (!status.value?.orgId) {
    message.warning('尚未获取组织信息，请刷新后再复制')
    return
  }
  try {
    await copyToClipboard(joinString(plain))
    message.success('加入串已复制，发给客户端即可登记')
  } catch (error) {
    message.error(String(error))
  }
}

/* ---------- 轮询 ---------- */

let timer: number | undefined
let autoTimer: number | undefined
let polling = false

function syncTimer() {
  if (connected.value && !timer) {
    timer = window.setInterval(pollTick, POLL_MS)
  } else if (!connected.value && timer) {
    window.clearInterval(timer)
    timer = undefined
  }
}

/** 已连接时每 2 秒刷新状态与设备池；不允许请求重入，失败下一轮继续 */
async function pollTick() {
  if (polling) return
  polling = true
  try {
    const next = await api.clusterRelayStatus()
    status.value = next
    nowTick.value = Date.now()
    if (next.state !== 'connected') {
      devices.value = []
      selectedDevices.value = []
      syncTimer()
      return
    }
    const pool = await api.clusterRelayPoolList()
    devices.value = Array.isArray(pool) ? pool : []
    const sessions = await api.clusterMasterSessions()
    masterSessions.value = Array.isArray(sessions) ? sessions : []
  } catch {
    /* 网络抖动时保持上一次快照 */
  } finally {
    polling = false
  }
}

/* ---------- 状态 / 票据 / 设备池加载 ---------- */

async function refreshStatus(showError = false) {
  statusLoading.value = true
  try {
    status.value = await api.clusterRelayStatus()
    nowTick.value = Date.now()
  } catch (error) {
    if (showError) message.error(`读取中转状态失败：${String(error)}`)
  } finally {
    statusLoading.value = false
  }
  syncTimer()
}

async function loadTickets(silent = false) {
  ticketsLoading.value = true
  try {
    const list = await api.clusterRelayTicketList()
    // 列表响应不含明文，用本页生成时留下的明文补齐，便于继续复制
    tickets.value = (Array.isArray(list) ? list : []).map((item) => ({
      ...item,
      ticket: plainTickets.value[item.ticketId] ?? null,
    }))
    nowTick.value = Date.now()
  } catch (error) {
    if (!silent) message.error(`读取票据失败：${String(error)}`)
  } finally {
    ticketsLoading.value = false
  }
}

async function loadPool(silent = false) {
  poolLoading.value = true
  try {
    const list = await api.clusterRelayPoolList()
    devices.value = Array.isArray(list) ? list : []
    nowTick.value = Date.now()
  } catch (error) {
    if (!silent) message.error(`读取设备池失败：${String(error)}`)
  } finally {
    poolLoading.value = false
  }
}

/* ---------- 连接 / 断开 ---------- */

async function connectRelay() {
  const url = relayUrl.value.trim()
  if (!url) {
    message.warning('请填写中转地址')
    return
  }
  if (!orgKey.value.trim()) {
    // 已保存过组织密钥时允许留空，直接使用保存的密钥连接
    if (savedSettings.value?.master.hasOrgKey) {
      await tryAutoConnect(false)
      return
    }
    message.warning('请填写组织密钥')
    return
  }
  manualDisconnect = false
  connecting.value = true
  try {
    localStorage.setItem(RELAY_URL_KEY, url)
    localStorage.setItem(RELAY_TUNNEL_KEY, String(tunnelPort.value))
  } catch {
    /* 隐私模式下写不进去，不影响本次连接 */
  }
  try {
    const next = await api.clusterRelayConnect({
      url,
      orgKey: orgKey.value.trim(),
      fingerprint: fingerprint.value.trim() || null,
      name: null,
      tls: tlsEnabled.value,
      tunnelPort: Number(tunnelPort.value) || 8443,
    })
    status.value = next
    if (next.state === 'connected') message.success('已连接中转服务')
    else message.error(next.lastError || '连接未能建立')
    await reloadAfterChange()
    await loadSavedSettings()
  } catch (error) {
    message.error(`连接失败：${String(error)}`)
    await refreshStatus()
  } finally {
    connecting.value = false
  }
}

async function disconnectRelay() {
  manualDisconnect = true
  disconnecting.value = true
  try {
    status.value = await api.clusterRelayDisconnect()
    tickets.value = []
    plainTickets.value = {}
    freshIds.value = []
    selectedDevices.value = []
    devices.value = []
    message.info('已断开中转服务')
    await reloadAfterChange()
  } catch (error) {
    message.error(`断开失败：${String(error)}`)
    await refreshStatus()
  } finally {
    disconnecting.value = false
  }
}

/** 读取已保存的 relay 配置：有保存值就回填表单，避免每次重新输入 */
async function loadSavedSettings() {
  try {
    const saved = await api.clusterRelaySettings()
    savedSettings.value = saved
    autoConnectEnabled.value = saved.master.autoConnect
    if (saved.master.url) relayUrl.value = saved.master.url
    if (saved.master.fingerprint) fingerprint.value = saved.master.fingerprint
    if (saved.master.tunnelPort) tunnelPort.value = saved.master.tunnelPort
    tlsEnabled.value = saved.master.tls
  } catch {
    /* 设置读取失败不阻塞手工连接 */
  }
}

async function onAutoConnectChange(checked: boolean | string | number) {
  const enabled = Boolean(checked)
  autoConnectEnabled.value = enabled
  try {
    await api.clusterRelaySettingsSet({ autoConnect: enabled })
    message.success(enabled ? '已开启记住并自动连接' : '已关闭自动连接')
  } catch (error) {
    message.error(`保存自动连接开关失败：${String(error)}`)
  }
}

/** 用已保存的组织密钥自动连接；断线与进入页面共用这一条路径 */
async function tryAutoConnect(silent = true) {
  if (autoBusy || connecting.value || connected.value || manualDisconnect) return
  const settings = savedSettings.value
  if (!settings?.master.hasOrgKey || !settings.master.url) return
  autoBusy = true
  connecting.value = true
  try {
    const next = await api.clusterRelayAutoConnect()
    status.value = next
    if (next.state === 'connected') {
      message.success('已使用保存的配置自动连接中转服务')
      await reloadAfterChange()
    }
  } catch (error) {
    if (!silent) message.error(`自动连接失败：${String(error)}`)
  } finally {
    connecting.value = false
    autoBusy = false
  }
}

/** 断线守候：状态异常且开启了自动连接时按 8 秒节流重试 */
async function autoTick() {
  if (manualDisconnect || !autoConnectEnabled.value || autoBusy || connecting.value) return
  if (Date.now() - lastAutoAttempt < AUTO_RETRY_MS) return
  lastAutoAttempt = Date.now()
  try {
    const next = await api.clusterRelayStatus()
    status.value = next
    if (next.state === 'connected') {
      syncTimer()
      return
    }
  } catch {
    return
  }
  await tryAutoConnect(true)
}

/** 一键开局：取首个配对任务创建公网任务，并邀请全部空闲设备 */
async function quickStart() {
  const session = pairingSessions.value[0]
  if (!session) {
    message.warning('请先在「主节点」页创建任务并保持配对阶段')
    return
  }
  if (!connected.value) {
    message.warning('请先连接中转服务')
    return
  }
  selectedLocalJob.value = session.jobId
  jobCreating.value = true
  try {
    const job = await api.clusterRelayJobCreate(
      session.jobId,
      jobDuration.value > 0 ? jobDuration.value : null,
      session.name,
    )
    selectedJobId.value = job.relayJobId
    // 一键开局连自动开始一起交给主控：设备就绪后由主控 watchdog 自动下发并开跑
    try {
      await api.clusterMasterAutoStart(job.localJobId, true, 'auto')
    } catch (error) {
      message.warning(`公网任务已创建，但开启自动开始失败：${String(error)}`)
    }
    await refreshStatus()
    await loadSessions(true)
    const ids = invitableIds.value
    if (ids.length) {
      await inviteDevices(ids, 'all')
    } else {
      message.success('公网任务已创建并开启自动开始；设备上线后点击「邀请全部空闲」即可')
    }
  } catch (error) {
    message.error(`一键开局失败：${String(error)}`)
  } finally {
    jobCreating.value = false
  }
}

/** 清除已保存的组织密钥，换主控/换组织时使用 */
async function forgetSavedKey() {
  try {
    await api.clusterRelaySettingsSet({ forgetOrgKey: true })
    orgKey.value = ''
    await loadSavedSettings()
    message.info('已清除保存的组织密钥')
  } catch (error) {
    message.error(`清除失败：${String(error)}`)
  }
}

/** 连接状态变化后立刻刷新各区块 */
async function reloadAfterChange() {
  syncTimer()
  await Promise.all([loadTickets(true), loadPool(true), loadSessions(true)])
}

/* ---------- 票据生成 / 撤销 ---------- */

async function createTickets() {
  ticketCreating.value = true
  try {
    const created = await api.clusterRelayTicketCreate(
      ticketForm.count,
      Math.round(ticketForm.ttlHours * 3600),
      ticketForm.maxUses,
    )
    created.forEach((item) => {
      if (item.ticket) plainTickets.value[item.ticketId] = item.ticket
    })
    freshIds.value = created.map((item) => item.ticketId)
    message.success(`已生成 ${created.length} 张票据，明文只在本次显示`)
    await loadTickets(true)
  } catch (error) {
    message.error(`生成票据失败：${String(error)}`)
  } finally {
    ticketCreating.value = false
  }
}

async function revokeTicket(ticketId: string) {
  try {
    await api.clusterRelayTicketRevoke(ticketId)
    message.success('票据已撤销')
    await loadTickets(true)
  } catch (error) {
    message.error(`撤销失败：${String(error)}`)
  }
}

/* ---------- 公网任务 ---------- */

async function loadSessions(silent = false) {
  sessionsLoading.value = true
  try {
    const list = await api.clusterMasterSessions()
    masterSessions.value = Array.isArray(list) ? list : []
    if (
      selectedLocalJob.value !== null &&
      !pairingSessions.value.some((item) => item.jobId === selectedLocalJob.value)
    ) {
      selectedLocalJob.value = pairingSessions.value[0]?.jobId ?? null
    }
    if (selectedLocalJob.value === null) {
      selectedLocalJob.value = pairingSessions.value[0]?.jobId ?? null
    }
    if (selectedJobId.value && !relayJobs.value.some((item) => item.relayJobId === selectedJobId.value)) {
      selectedJobId.value = relayJobs.value[0]?.relayJobId ?? null
    }
    if (!selectedJobId.value && relayJobs.value.length) {
      selectedJobId.value = relayJobs.value[0].relayJobId
    }
  } catch (error) {
    if (!silent) message.error(`读取主控任务失败：${String(error)}`)
  } finally {
    sessionsLoading.value = false
  }
}

async function createRelayJob() {
  const jobId = selectedLocalJob.value
  if (!jobId) {
    message.warning('请选择一个处于配对阶段的主控任务')
    return
  }
  const session = pairingSessions.value.find((item) => item.jobId === jobId)
  if (!session) {
    message.warning('该主控任务已不在配对阶段，无法创建公网任务')
    return
  }
  jobCreating.value = true
  try {
    const job = await api.clusterRelayJobCreate(
      jobId,
      jobDuration.value > 0 ? jobDuration.value : null,
      session.name,
    )
    selectedJobId.value = job.relayJobId
    message.success('公网任务已创建，并已开启自动接受加入申请')
    await refreshStatus()
    await loadSessions(true)
  } catch (error) {
    message.error(`创建公网任务失败：${String(error)}`)
  } finally {
    jobCreating.value = false
  }
}

/** 邀请结果按状态汇总，部分失败时列出原因 */
function summarizeInvites(results: RelayInviteOutcome[]) {
  const pending = results.filter((item) => item.status === 'pending').length
  const failed = results.filter((item) => item.status !== 'pending')
  if (!failed.length) {
    message.success(`已向 ${pending} 台设备发出邀请，等待对方确认`)
    return
  }
  const reasonText: Record<string, string> = {
    offline: '离线',
    busy: '忙或已被邀请',
    rejected: '已关闭允许邀请',
    rate_limited: '频率超限',
    invalid: '设备无效',
  }
  const detail = failed
    .map((item) => `${item.deviceId || '未知设备'}：${reasonText[item.status] ?? item.status}`)
    .join('；')
  if (pending > 0) message.warning(`已邀请 ${pending} 台；未发出 ${failed.length} 台（${detail}）`)
  else message.error(`邀请未发出：${detail}`)
}

async function inviteDevices(deviceIds: string[], busyKey: string) {
  const job = selectedJob.value
  if (!job) {
    message.warning('请先创建或选择一个公网任务')
    return
  }
  if (selectedLocalSnapshot.value && selectedLocalSnapshot.value.status !== 'pairing') {
    message.warning('主控任务已离开配对阶段，不能再邀请新设备')
    return
  }
  const ids = deviceIds.filter((item) => item)
  if (!ids.length) {
    message.warning('没有可邀请的设备')
    return
  }
  inviteBusy.value = busyKey
  try {
    const results = await api.clusterRelayJobInvite(job.relayJobId, ids)
    summarizeInvites(results)
    selectedDevices.value = []
    await Promise.all([loadPool(true), refreshStatus()])
  } catch (error) {
    message.error(`邀请失败：${String(error)}`)
  } finally {
    inviteBusy.value = ''
  }
}

function inviteOne(device: RelayPoolDevice) {
  if (!invitable(device)) return
  void inviteDevices([device.deviceId], device.deviceId)
}

function inviteSelected() {
  const ids = selectedDevices.value.filter((id) =>
    poolRows.value.some((device) => device.deviceId === id && invitable(device)),
  )
  if (!ids.length) {
    message.warning('选中的设备已离线、忙碌或不允许邀请')
    return
  }
  void inviteDevices(ids, 'selected')
}

function inviteAllIdle() {
  void inviteDevices(invitableIds.value, 'all')
}

async function cancelInvites() {
  const job = selectedJob.value
  if (!job) return
  try {
    await api.clusterRelayJobCancelInvites(job.relayJobId)
    message.info('已取消待处理邀请')
    await Promise.all([loadPool(true), refreshStatus()])
  } catch (error) {
    message.error(`取消失败：${String(error)}`)
  }
}

const taskCodeBusy = ref(false)
const taskCode = ref<RelayTaskCode | null>(null)

async function generateTaskCode() {
  const job = selectedJob.value
  if (!job) return
  taskCodeBusy.value = true
  try {
    taskCode.value = await api.clusterRelayTaskCodeCreate(job.relayJobId, 1800, 1)
    message.success('已生成一次性任务码（30 分钟内有效、单次使用）')
  } catch (error) {
    message.error(`生成任务码失败：${String(error)}`)
  } finally {
    taskCodeBusy.value = false
  }
}

async function revokeTaskCode() {
  const job = selectedJob.value
  if (!job || !taskCode.value) return
  try {
    await api.clusterRelayTaskCodeRevoke(job.relayJobId, taskCode.value.code)
    taskCode.value = null
    message.info('任务码已撤销')
  } catch (error) {
    message.error(`撤销任务码失败：${String(error)}`)
  }
}

function taskCodeCommand(): string {
  if (!taskCode.value) return ''
  const url = relayUrl.value.trim() || '<relay地址>'
  return `astroman-agent join --task ${taskCode.value.code} --relay-url ${url}`
}

async function copyTaskCodeCommand() {
  await copyToClipboard(taskCodeCommand())
  message.success('已复制任务码命令')
}

async function closeRelayJob() {
  const job = selectedJob.value
  if (!job) return
  try {
    await api.clusterRelayJobClose(job.relayJobId)
    message.info('公网任务已关闭')
    selectedJobId.value = null
    await Promise.all([refreshStatus(), loadSessions(true)])
  } catch (error) {
    message.error(`关闭失败：${String(error)}`)
  }
}

let relayUnlisten: UnlistenFn | undefined

function handleRelayEvent(payload: RelayEvent) {
  if (payload.type === 'tunnel.error') {
    message.error(`隧道建立失败：${payload.message ?? '未知原因'}`)
    return
  }
  const device = payload.deviceId ? `设备 ${payload.deviceId} ` : ''
  switch (payload.event) {
    case 'inviteAccepted':
      message.success(`${device}已接受邀请，隧道正在建立`)
      break
    case 'inviteRejected':
      message.warning(`${device}拒绝了邀请`)
      break
    case 'inviteTimeout':
      message.warning(`${device}的邀请已超时`)
      break
    case 'tunnelClosed':
      // 对端接受了邀请但隧道没接通：明确提示并刷新设备池，便于立刻重新邀请
      message.warning(
        `${device}的公网隧道未能建立${
          payload.reason === 'not_spliced' ? '（对端未接入）' : ''
        }，可在设备池重新邀请`,
      )
      break
    case 'invitesCancelled':
      message.info('待处理邀请已取消')
      break
    default:
      return
  }
  void loadPool(true)
  void refreshStatus()
}

/* ---------- 目标白名单（默认拒绝） ---------- */
const allowlistText = ref('')
const allowlistBusy = ref(false)

async function loadAllowlist() {
  try {
    allowlistText.value = (await api.clusterRelayAllowlistGet()).join('\n')
  } catch (error) {
    message.error(`读取目标白名单失败：${error}`)
  }
}

async function saveAllowlist() {
  allowlistBusy.value = true
  try {
    const entries = allowlistText.value
      .split('\n')
      .map((item) => item.trim())
      .filter((item) => item.length > 0)
    const saved = await api.clusterRelayAllowlistSet(entries)
    allowlistText.value = saved.join('\n')
    message.success(
      saved.length > 0
        ? `已保存 ${saved.length} 条白名单规则`
        : '已清空白名单：公网任务将全部拒绝',
    )
  } catch (error) {
    message.error(String(error))
  } finally {
    allowlistBusy.value = false
  }
}

/* ---------- 证书信任：首次连接固化指纹，轮换时显式重置 ---------- */
const trustBusy = ref(false)

async function resetTrust() {
  const url = relayUrl.value.trim()
  if (!url) {
    message.warning('请先填写中转地址')
    return
  }
  trustBusy.value = true
  try {
    await api.clusterRelayTrustReset(url)
    message.success('已清除该地址的证书信任，下次连接会重新固化指纹')
  } catch (error) {
    message.error(String(error))
  } finally {
    trustBusy.value = false
  }
}

onMounted(async () => {
  await refreshStatus()
  await loadSavedSettings()
  await loadAllowlist()
  await loadTickets(true)
  await loadSessions(true)
  if (connected.value) await loadPool(true)
  else if (autoConnectEnabled.value && savedSettings.value?.master.hasOrgKey) {
    // 已保存密钥时进页面直接恢复连接，无需重新输入
    await tryAutoConnect(true)
  }
  autoTimer = window.setInterval(autoTick, AUTO_RETRY_MS)
  try {
    relayUnlisten = await listen<RelayEvent>('cluster:relay-event', (event) => {
      handleRelayEvent(event.payload)
    })
  } catch (error) {
    console.error('relay 事件监听失败', error)
  }
})

onBeforeUnmount(() => {
  if (timer) window.clearInterval(timer)
  timer = undefined
  if (autoTimer) window.clearInterval(autoTimer)
  autoTimer = undefined
  relayUnlisten?.()
  relayUnlisten = undefined
})
</script>

<template>
  <!-- A. 中转连接 -->
  <section class="fm-card panel">
    <header class="panel-head">
      <div class="panel-title">
        <h3>中转连接</h3>
        <span class="panel-sub">设备只需能访问中转地址，无需公网入站端口</span>
      </div>
      <div class="panel-actions">
        <span class="st-pill" :class="stateTone">
          <i class="pill-dot" />
          {{ stateText }}
        </span>
        <a-button size="small" :loading="statusLoading" @click="refreshStatus(true)">刷新</a-button>
      </div>
    </header>
    <div class="panel-body">
      <div class="relay-steps">
        <span><b>1</b> 连接中转</span>
        <span><b>2</b> 一键开局</span>
        <span><b>3</b> 邀请设备</span>
        <span class="steps-hint">连接参数会加密保存，断线自动重连</span>
      </div>
      <div class="field-grid relay-connect-grid">
        <label class="field">
          <span class="field-label">中转地址</span>
          <a-input
            v-model:value="relayUrl"
            placeholder="relay.example.com:443"
            allow-clear
            :disabled="formLocked"
          />
        </label>
        <label class="field">
          <span class="field-label">组织密钥</span>
          <a-input-password
            v-model:value="orgKey"
            :placeholder="savedSettings?.master.hasOrgKey ? '已保存，可留空直接连接' : '连接后会加密保存'"
            :disabled="formLocked"
          />
          <span class="field-hint">
            <template v-if="savedSettings?.master.hasOrgKey">
              <a-tag color="green">已保存</a-tag>
              <a @click="forgetSavedKey">清除</a>
            </template>
            <template v-else>来自 relay-ctl handoff / info</template>
          </span>
        </label>
        <label class="field">
          <span class="field-label">证书指纹（可选）</span>
          <a-input
            v-model:value="fingerprint"
            placeholder="SHA-256，自签证书必填"
            allow-clear
            :disabled="formLocked"
          />
        </label>
        <label class="field field-tunnel">
          <span class="field-label">隧道端口</span>
          <a-input-number
            v-model:value="tunnelPort"
            :min="1"
            :max="65535"
            class="w-full"
            :disabled="formLocked"
          />
        </label>
      </div>
      <div class="switch-row">
        <label class="tls-switch">
          <a-switch v-model:checked="tlsEnabled" :disabled="formLocked" />
          <span>使用 TLS</span>
        </label>
        <label class="tls-switch" title="保存地址/指纹/组织密钥，进入页面和断线后自动重连">
          <a-switch
            v-model:checked="autoConnectEnabled"
            size="small"
            :disabled="connecting"
            @change="onAutoConnectChange"
          />
          <span>记住并自动连接</span>
        </label>
        <a
          class="trust-reset"
          :class="{ disabled: trustBusy }"
          title="证书轮换或换服务器后，清除已固化的指纹再连接"
          @click="resetTrust"
        >
          重置信任
        </a>
        <span class="row-spacer" />
        <a-space>
          <a-button
            v-if="!connected"
            type="primary"
            :loading="connecting"
            :disabled="disconnecting"
            @click="connectRelay"
          >
            连接
          </a-button>
          <a-button v-else danger :loading="disconnecting" @click="disconnectRelay">断开</a-button>
        </a-space>
      </div>

      <div class="relay-meta">
        <span class="meta-item"><i>relayId</i><b class="mono">{{ status?.relayId || '—' }}</b></span>
        <span class="meta-item"><i>orgId</i><b class="mono">{{ status?.orgId || '—' }}</b></span>
        <span class="meta-item"><i>role</i><b class="mono">{{ status?.role || '—' }}</b></span>
        <span class="meta-item"><i>设备</i><b>{{ status?.deviceCount ?? 0 }}</b> 台</span>
        <span class="meta-item"><i>票据</i><b>{{ status?.ticketCount ?? 0 }}</b> 张</span>
        <span class="meta-item"><i>连接时间</i><b>{{ fmtTime(status?.connectedAt) }}</b></span>
      </div>
      <p v-if="status?.lastError" class="error-line">最近错误：{{ status.lastError }}</p>
    </div>
  </section>

  <!-- D. 公网任务 -->
  <section class="fm-card panel">
    <header class="panel-head">
      <div class="panel-title">
        <h3>公网任务</h3>
        <span class="panel-sub">
          从本地配对阶段的主控任务创建；创建后自动接受被邀请设备的加入申请
        </span>
      </div>
      <div class="panel-actions buddy-safe">
        <a-tooltip
          :title="
            !connected
              ? '先连接中转服务'
              : !pairingSessions.length
                ? '先在「主节点」页创建任务并保持配对阶段'
                : '用首个配对任务创建公网任务，邀请全部空闲设备，并开启「从机就绪后自动开始」'
          "
        >
          <a-button
            type="primary"
            size="small"
            :loading="jobCreating"
            :disabled="!connected || !pairingSessions.length"
            @click="quickStart"
          >
            一键开局
          </a-button>
        </a-tooltip>
        <a-button size="small" :loading="sessionsLoading" @click="loadSessions()">刷新任务</a-button>
      </div>
    </header>
    <div class="panel-body">
      <div class="field-grid job-grid">
        <label class="field">
          <span class="field-label">本地主控任务（仅配对阶段）</span>
          <a-select
            v-model:value="selectedLocalJob"
            :loading="sessionsLoading"
            :options="
              pairingSessions.map((item) => ({
                value: item.jobId,
                label: `${item.name}（端口 ${item.port}）`,
              }))
            "
            placeholder="先在主节点页创建并保持配对"
            class="w-full"
            :disabled="!connected"
          />
        </label>
        <label class="field">
          <span class="field-label">计划时长（秒）</span>
          <a-input-number v-model:value="jobDuration" :min="0" :max="86400" class="w-full" />
        </label>
        <div class="field">
          <span class="field-label">创建</span>
          <a-button
            type="primary"
            block
            :loading="jobCreating"
            :disabled="!connected || !selectedLocalJob"
            @click="createRelayJob"
          >
            创建公网任务
          </a-button>
        </div>
        <label class="field">
          <span class="field-label">当前公网任务</span>
          <a-select
            v-model:value="selectedJobId"
            :options="
              relayJobs.map((item) => ({
                value: item.relayJobId,
                label: `${item.name || item.relayJobId}（${item.relayJobId}）`,
              }))
            "
            placeholder="暂无"
            allow-clear
            show-search
            option-filter-prop="label"
            class="w-full"
          />
        </label>
      </div>

      <div v-if="selectedJob" class="relay-job">
        <div class="relay-job-meta">
          <span class="meta-item"><i>relay 任务</i><b class="mono">{{ selectedJob.relayJobId }}</b></span>
          <span class="meta-item"><i>本地任务</i><b class="mono">#{{ selectedJob.localJobId }}</b></span>
          <span class="meta-item target-item" :title="selectedJob.target || '—'">
            <i>目标</i><b class="mono">{{ selectedJob.target || '—' }}</b>
          </span>
          <span class="meta-item"><i>总并发</i><b>{{ selectedJob.concurrency }}</b></span>
          <span class="meta-item" title="由 relay welcome.limits.maxNodesPerJob 下发">
            <i>单任务上限</i><b>{{ status?.maxNodesPerJob ?? '—' }}</b> 台
          </span>
          <span v-if="selectedJob.durationSec" class="meta-item">
            <i>时长</i><b>{{ selectedJob.durationSec }}s</b>
          </span>
          <span v-if="selectedLocalSnapshot" class="meta-item">
            <i>本地节点</i><b>{{ selectedLocalSnapshot.nodes.length }}</b>
            <i>状态</i><b>{{ selectedLocalSnapshot.status }}</b>
          </span>
        </div>
        <div class="relay-job-actions">
          <a-space wrap>
            <a-button
              size="small"
              type="primary"
              :loading="inviteBusy === 'selected'"
              :disabled="!connected"
              @click="inviteSelected"
            >
              邀请选中（{{ selectedDevices.length }}）
            </a-button>
            <a-button
              size="small"
              :loading="inviteBusy === 'all'"
              :disabled="!connected"
              @click="inviteAllIdle"
            >
              邀请全部空闲（{{ invitableIds.length }}）
            </a-button>
            <a-button
              size="small"
              :loading="taskCodeBusy"
              :disabled="!connected"
              @click="generateTaskCode"
            >
              生成一次性任务码
            </a-button>
            <a-button size="small" :disabled="!connected" @click="cancelInvites">
              取消待处理邀请
            </a-button>
            <a-popconfirm
              title="关闭后将取消失败邀请并断开相关隧道，确认？"
              ok-text="关闭"
              cancel-text="取消"
              @confirm="closeRelayJob"
            >
              <a-button size="small" danger :disabled="!connected">关闭公网任务</a-button>
            </a-popconfirm>
          </a-space>
        </div>
        <div v-if="taskCode" class="task-code-box">
          <div class="task-code-line">
            <span>一次性任务码</span>
            <b class="mono">{{ taskCode.code }}</b>
            <span class="task-code-expire">
              {{ Math.max(0, Math.round((taskCode.expiresAt - Date.now()) / 60000)) }} 分钟后过期
            </span>
          </div>
          <code class="task-code-cmd">{{ taskCodeCommand() }}</code>
          <a-space>
            <a-button size="small" @click="copyTaskCodeCommand">复制命令</a-button>
            <a-button size="small" danger @click="revokeTaskCode">撤销任务码</a-button>
          </a-space>
        </div>
      </div>
      <div v-else class="pool-empty">
        创建公网任务后，在下方设备池选择设备邀请；对方确认后隧道会自动建立。
      </div>
    </div>
  </section>

  <!-- E. 目标白名单 -->
  <section class="fm-card panel">
    <header class="panel-head">
      <div class="panel-title">
        <h3>目标白名单</h3>
        <span class="panel-sub">公网任务默认拒绝；只有命中的目标才允许创建，避免被当成压测跳板</span>
      </div>
      <div class="panel-actions">
        <span class="st-pill" :class="allowlistText.trim() ? 'ok' : 'warn'">
          {{ allowlistText.trim() ? '已配置' : '未配置 · 全部拒绝' }}
        </span>
      </div>
    </header>
    <div class="panel-body">
      <a-textarea
        v-model:value="allowlistText"
        :rows="5"
        class="allowlist-input"
        placeholder="每行一条，例如：&#10;example.com&#10;*.api.example.com&#10;203.0.113.10&#10;10.0.0.0/8&#10;pay.example.com:8443"
      />
      <div class="allowlist-actions">
        <span class="hint">
          支持精确域名、<b>*.</b> 后缀、IP、IPv4 CIDR，可加 <b>:端口</b> 限定；<b>*</b> 表示放开全部（不建议）。
        </span>
        <a-button type="primary" size="small" :loading="allowlistBusy" @click="saveAllowlist">
          保存白名单
        </a-button>
      </div>
    </div>
  </section>

  <!-- B. 登记票据 -->
  <section class="fm-card panel">
    <header class="panel-head">
      <div class="panel-title">
        <h3>登记票据</h3>
        <span class="panel-sub">明文票据只在生成时显示一次，客户端凭票据加入组织</span>
      </div>
      <div class="panel-actions">
        <a-button size="small" :loading="ticketsLoading" @click="loadTickets()">刷新</a-button>
      </div>
    </header>
    <div class="panel-body">
      <div class="field-grid ticket-grid">
        <label class="field">
          <span class="field-label">数量（1–20）</span>
          <a-input-number v-model:value="ticketForm.count" :min="1" :max="20" class="w-full" />
        </label>
        <label class="field">
          <span class="field-label">有效期（小时）</span>
          <a-input-number v-model:value="ticketForm.ttlHours" :min="1" :max="720" class="w-full" />
        </label>
        <label class="field">
          <span class="field-label">每张可用次数（1–100）</span>
          <a-input-number v-model:value="ticketForm.maxUses" :min="1" :max="100" class="w-full" />
        </label>
        <div class="field">
          <span class="field-label">操作</span>
          <a-button
            type="primary"
            block
            :loading="ticketCreating"
            :disabled="!connected"
            :title="connected ? '' : '先连接中转服务'"
            @click="createTickets"
          >
            生成票据
          </a-button>
        </div>
      </div>
      <p class="form-hint">生成后点「复制加入串」发给施压机；明文只显示这一次。</p>

      <a-table
        size="small"
        :columns="TICKET_COLUMNS"
        :data-source="ticketRows"
        :loading="ticketsLoading"
        :pagination="false"
        :row-class-name="ticketRowClass"
        row-key="ticketId"
        :scroll="{ x: 900, y: 260 }"
      >
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'ticketId'">
            <span class="mono">{{ record.ticketId }}</span>
            <div v-if="record.plain" class="mono plain-line">{{ record.plain }}</div>
            <div v-else class="muted-line">明文仅在生成时显示一次</div>
          </template>
          <template v-else-if="column.key === 'expiresAt'">
            <span :class="{ 'danger-text': !record.revoked && record.expiresAt <= nowTick }">
              {{ fmtTime(record.expiresAt) }}
            </span>
          </template>
          <template v-else-if="column.key === 'status'">
            <a-tag :color="record.color">{{ record.text }}</a-tag>
          </template>
          <template v-else-if="column.key === 'action'">
            <a-space>
              <a v-if="record.plain" @click="copyJoinString(record.plain)">复制加入串</a>
              <a-tooltip v-else title="明文仅在生成时显示一次，之后无法再复制">
                <span class="disabled-link">复制加入串</span>
              </a-tooltip>
              <a-popconfirm
                title="撤销后该票据无法再用于登记，确认撤销？"
                ok-text="撤销"
                cancel-text="取消"
                :disabled="record.revoked"
                @confirm="revokeTicket(record.ticketId)"
              >
                <a :class="{ 'disabled-link': record.revoked }">撤销</a>
              </a-popconfirm>
            </a-space>
          </template>
        </template>
      </a-table>
    </div>
  </section>

  <!-- C. 设备池 -->
  <section class="fm-card panel">
    <header class="panel-head">
      <div class="panel-title">
        <h3>设备池</h3>
        <span class="panel-sub">中转侧登记的客户端设备，心跳与负载来自各设备上报</span>
      </div>
      <div class="panel-actions pool-filters">
        <a-select
          v-model:value="poolState"
          size="small"
          style="width: 110px"
          :options="POOL_STATE_OPTIONS"
        />
        <a-input
          v-model:value="labelKeyword"
          size="small"
          placeholder="按标签筛选"
          allow-clear
          style="width: 160px"
        />
        <a-button size="small" :loading="poolLoading" @click="loadPool()">刷新</a-button>
      </div>
    </header>
    <a-table
      size="small"
      :columns="POOL_COLUMNS"
      :data-source="poolRows"
      :loading="poolLoading"
      :pagination="false"
      :row-selection="rowSelection"
      row-key="deviceId"
      :scroll="{ x: 1760, y: 360 }"
    >
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'device'">
          <div class="device-name">{{ record.name }}</div>
          <div class="mono muted-line">{{ record.deviceId }}</div>
        </template>
        <template v-else-if="column.key === 'labels'">
          <a-space v-if="record.labels.length" wrap size="small">
            <a-tag v-for="label in record.labels" :key="label">{{ label }}</a-tag>
          </a-space>
          <span v-else>—</span>
        </template>
        <template v-else-if="column.key === 'platform'">
          {{ record.os || '—' }} / {{ record.arch || '—' }}
        </template>
        <template v-else-if="column.key === 'capacity'">
          {{ fmtInt(record.cores) }} 核 / {{ fmtInt(record.memGb) }} GB
        </template>
        <template v-else-if="column.key === 'budget'">{{ fmtInt(record.budget) }}</template>
        <template v-else-if="column.key === 'state'">
          <a-tag :color="deviceStateColor(record)">{{ deviceStateText(record) }}</a-tag>
        </template>
        <template v-else-if="column.key === 'allowInvite'">
          <a-tag :color="record.allowInvite ? 'blue' : 'default'">
            {{ record.allowInvite ? '允许' : '拒绝' }}
          </a-tag>
        </template>
        <template v-else-if="column.key === 'currentJobId'">
          <span class="mono">{{ record.currentJobId || '—' }}</span>
        </template>
        <template v-else-if="column.key === 'host'">{{ hostText(record) }}</template>
        <template v-else-if="column.key === 'lastSeen'">
          <span :class="{ 'danger-text': !record.online }">{{ fmtTime(record.lastSeen) }}</span>
        </template>
        <template v-else-if="column.key === 'rtt'">
          {{ record.rttMs === null || record.rttMs === undefined ? '—' : `${record.rttMs} ms` }}
        </template>
        <template v-else-if="column.key === 'version'">
          <span class="mono">{{ record.version || '—' }}</span>
        </template>
        <template v-else-if="column.key === 'action'">
          <a-tooltip :title="selectedJob ? (invitable(record) ? '' : '设备离线、忙或未允许邀请') : '请先创建公网任务'">
            <a-button
              size="small"
              :loading="inviteBusy === record.deviceId"
              :disabled="!selectedJob || !invitable(record)"
              @click="inviteOne(record)"
            >
              邀请
            </a-button>
          </a-tooltip>
        </template>
      </template>
      <template #emptyText>
        <div class="pool-empty">还没有设备登记，生成票据发给客户端</div>
      </template>
    </a-table>
  </section>
</template>

<style scoped>
.panel {
  margin-bottom: 12px;
  overflow: hidden;
}

.panel-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 16px;
  padding: 11px 16px;
  border-bottom: 1px solid var(--fm-border);
}

.panel-head h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--fm-text);
}

.panel-title {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 4px 10px;
}

.panel-sub {
  margin: 0;
  font-size: 11px;
  line-height: 1.5;
  color: var(--fm-muted);
}

.panel-body {
  padding: 14px 16px 16px;
}

.panel-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

/* 宇航员挂件默认停在右侧，给该卡片按钮留出避让空间 */
.panel-actions.buddy-safe {
  padding-right: 72px;
}

.pool-filters {
  justify-content: flex-end;
}

/* ---------- 状态胶囊 ---------- */
.st-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 20px;
  padding: 0 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
  font-family: var(--fm-font-mono);
  font-size: 10px;
  letter-spacing: 0.04em;
  color: var(--fm-muted);
  white-space: nowrap;
}

.pill-dot {
  width: 5px;
  height: 5px;
  border-radius: var(--fm-radius-pill);
  background: currentColor;
}

.st-pill.info {
  color: var(--fm-primary);
  border-color: color-mix(in srgb, var(--fm-primary) 32%, transparent);
  background: color-mix(in srgb, var(--fm-primary) 8%, transparent);
}

.st-pill.ok {
  color: var(--fm-success);
  border-color: color-mix(in srgb, var(--fm-success) 32%, transparent);
  background: color-mix(in srgb, var(--fm-success) 8%, transparent);
}

.st-pill.bad {
  color: var(--fm-danger);
  border-color: color-mix(in srgb, var(--fm-danger) 32%, transparent);
  background: color-mix(in srgb, var(--fm-danger) 8%, transparent);
}

/* ---------- 连接卡 ---------- */
.relay-steps {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 18px;
  margin-bottom: 14px;
  padding: 10px 12px;
  border: 1px dashed var(--fm-border);
  border-radius: var(--fm-radius);
  background: color-mix(in srgb, var(--fm-surface) 70%, transparent);
  font-size: 12px;
  color: var(--fm-text-2);
}

.relay-steps b {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  margin-right: 6px;
  border-radius: var(--fm-radius-pill);
  background: color-mix(in srgb, var(--fm-primary) 14%, transparent);
  color: var(--fm-primary);
  font-size: 11px;
  font-weight: 600;
}

.relay-steps .steps-hint {
  margin-left: auto;
  color: var(--fm-muted);
}

.field-grid {
  display: grid;
  gap: 12px;
  align-items: start;
}

.relay-connect-grid {
  grid-template-columns: minmax(200px, 1.35fr) minmax(210px, 1.2fr) minmax(200px, 1.15fr) 112px;
}

.job-grid {
  grid-template-columns: minmax(240px, 1.8fr) 128px 150px minmax(220px, 1.5fr);
  align-items: end;
}

.ticket-grid {
  grid-template-columns: 120px 130px 168px minmax(120px, 160px);
  align-items: end;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

.field-label {
  font-size: 12px;
  color: var(--fm-muted);
  line-height: 1.4;
}

.field-hint {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 20px;
  font-size: 11px;
  color: var(--fm-muted);
}

.field-hint :deep(.ant-tag) {
  margin-inline-end: 0;
}

.form-hint {
  margin: 10px 0;
  font-size: 11.5px;
  color: var(--fm-muted);
}

.switch-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 18px;
  margin-top: 14px;
}

.row-spacer {
  flex: 1;
}

@media (max-width: 1100px) {
  .relay-connect-grid,
  .job-grid,
  .ticket-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 640px) {
  .relay-connect-grid,
  .job-grid,
  .ticket-grid {
    grid-template-columns: minmax(0, 1fr);
  }
  .relay-steps .steps-hint {
    margin-left: 0;
  }
}

.connect-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}

.tls-switch {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--fm-text-2);
  cursor: pointer;
}

.relay-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 12px;
  padding-top: 12px;
  border-top: 1px dashed var(--fm-border);
}

.meta-item {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  padding: 3px 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface);
  font-size: 11.5px;
  color: var(--fm-muted);
}

.meta-item i {
  font-style: normal;
  color: var(--fm-muted);
}

.meta-item b {
  max-width: 260px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 500;
  color: var(--fm-text-2);
}

.meta-item.target-item {
  flex: 1 1 220px;
  min-width: 0;
}

.meta-item.target-item b {
  max-width: none;
  flex: 1;
}

.error-line {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--fm-danger);
}

/* ---------- 公网任务 ---------- */
.relay-job {
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px dashed var(--fm-border);
}

.relay-job-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
}

.relay-job-actions {
  display: flex;
  justify-content: flex-end;
}

/* ---------- 票据 ---------- */
.plain-line {
  font-size: 11px;
  color: var(--fm-brass-text);
  word-break: break-all;
}

.muted-line {
  font-size: 11px;
  color: var(--fm-muted);
}

.saved-line {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 4px;
  font-size: 11px;
}

.disabled-link {
  color: var(--fm-muted);
  cursor: not-allowed;
}

.danger-text {
  color: var(--fm-danger);
}

:deep(.ticket-fresh) > td {
  background: color-mix(in srgb, var(--fm-brass) 10%, transparent);
}

/* ---------- 设备池 ---------- */
.w-full {
  width: 100%;
}

.device-name {
  font-size: 12.5px;
  color: var(--fm-text);
}

.pool-empty {
  padding: 18px 0;
  font-size: 12.5px;
  color: var(--fm-muted);
}

/* ---------- 目标白名单 ---------- */
.allowlist-input {
  font-family: var(--fm-font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
  font-size: 12px;
}

.allowlist-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  justify-content: space-between;
  margin-top: 8px;
}

.allowlist-actions .hint {
  margin: 0;
  flex: 1 1 auto;
  min-width: 0;
}

/* 重置信任：低频操作，做成文字链，避免和主按钮抢注意力 */
.trust-reset {
  font-size: 12px;
  color: var(--fm-muted);
  cursor: pointer;
  text-decoration: underline dotted;
}

.trust-reset:hover {
  color: var(--fm-primary);
}

.trust-reset.disabled {
  pointer-events: none;
  opacity: 0.6;
}

.task-code-box {
  margin-top: 10px;
  padding: 10px 12px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.task-code-line {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  color: var(--fm-text-2);
  font-size: 12px;
}

.task-code-line b {
  color: var(--fm-text);
  font-size: 16px;
  letter-spacing: 1px;
}

.task-code-expire {
  color: var(--fm-muted);
}

.task-code-cmd {
  font-family: var(--fm-font-mono);
  font-size: 12px;
  padding: 6px 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  color: var(--fm-text);
  word-break: break-all;
}
</style>
