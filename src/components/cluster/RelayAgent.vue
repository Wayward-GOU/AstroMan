<script setup lang="ts">
/**
 * 公网接入（relay agent）
 *
 * 被邀请端的完整流程：粘贴主控发来的加入串 → 登记到组织 → 保持在线 →
 * 收到邀请后在本机确认 → 自动建立隧道并复用现有从节点会话加入任务。
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { message } from 'ant-design-vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import * as api from '@/api'
import { parseRelayJoin } from '@/utils/relayJoin'
import type {
  RelayAgentConnectPayload,
  RelayAgentStatus,
  RelayInvite,
  RelaySettingsView,
  RelayState,
} from '@/types/cluster'

const RELAY_AGENT_URL_KEY = 'astroman:cluster-relay-agent-url'
const AUTO_RETRY_MS = 8000

const STATE_TEXT: Record<RelayState, string> = {
  disconnected: '未接入',
  connecting: '接入中',
  connected: '已接入',
  error: '错误',
}

const STATE_TONE: Record<RelayState, string> = {
  disconnected: '',
  connecting: 'info',
  connected: 'ok',
  error: 'bad',
}

/* ---------- 接入表单 ---------- */

const joinText = ref('')
const relayUrl = ref(localStorage.getItem(RELAY_AGENT_URL_KEY) ?? '')
const orgId = ref('')
const ticket = ref('')
const fingerprint = ref('')
const tunnelPort = ref(8443)
const tlsEnabled = ref(true)

const status = ref<RelayAgentStatus | null>(null)
const statusLoading = ref(false)
const connecting = ref(false)
const disconnecting = ref(false)
const allowInviteBusy = ref(false)
/** 已保存的接入配置：设备令牌只返回是否保存 */
const savedSettings = ref<RelaySettingsView | null>(null)
const autoAcceptEnabled = ref(false)
const autoReconnectEnabled = ref(true)
/** 用户主动断开后暂停自动重连 */
let manualDisconnect = false
let autoBusy = false
let autoJoinBusy = false
let autoJoinTimer: number | undefined

const relayState = computed<RelayState>(() => status.value?.state ?? 'disconnected')
const connected = computed(() => relayState.value === 'connected')
const stateText = computed(() => STATE_TEXT[relayState.value])
const stateTone = computed(() => STATE_TONE[relayState.value])
const formLocked = computed(() => connected.value || connecting.value || disconnecting.value)
const activeJob = computed(() => status.value?.activeJobId ?? null)

const invites = computed(() => status.value?.invites ?? [])
const pendingInvites = computed(() => invites.value.filter((item) => item.status === 'pending'))
const recentInvites = computed(() => invites.value.filter((item) => item.status !== 'pending'))

/* ---------- 同意弹窗 ---------- */

const consentOpen = ref(false)
const currentInvite = ref<RelayInvite | null>(null)
const responding = ref(false)
const nowTick = ref(Date.now())

const consentRemain = computed(() => {
  const invite = currentInvite.value
  if (!invite?.expiresAt) return 0
  return Math.max(0, Math.ceil((invite.expiresAt - nowTick.value) / 1000))
})

const INVITE_STATUS_TEXT: Record<string, string> = {
  pending: '待确认',
  accepted: '已接受',
  rejected: '已拒绝',
  cancelled: '已取消',
  timeout: '已过期',
  failed: '加入失败',
}

function inviteStatusText(invite: RelayInvite): string {
  return INVITE_STATUS_TEXT[invite.status] ?? invite.status
}

function inviteStatusColor(invite: RelayInvite): string {
  if (invite.status === 'pending') return 'blue'
  if (invite.status === 'accepted') return 'green'
  if (invite.status === 'rejected') return 'orange'
  if (invite.status === 'failed') return 'red'
  return 'default'
}

/* ---------- 加入串解析 ---------- */

function parseJoinString(text: string) {
  const parsed = parseRelayJoin(text)
  if (!parsed.ok) {
    message.warning(parsed.error)
    return
  }
  relayUrl.value = parsed.value.url
  orgId.value = parsed.value.orgId
  ticket.value = parsed.value.ticket
  fingerprint.value = parsed.value.fingerprint
  tunnelPort.value = parsed.value.tunnelPort
  joinText.value = ''
  message.success('加入串已解析，确认信息后点击「接入」')
}

/** 粘贴完整加入串后自动解析并接入，避免"解析→再点接入"两步 */
async function autoJoinAndConnect(raw: string) {
  const parsed = parseRelayJoin(raw)
  if (!parsed.ok) {
    message.warning(parsed.error)
    return
  }
  relayUrl.value = parsed.value.url
  orgId.value = parsed.value.orgId
  ticket.value = parsed.value.ticket
  fingerprint.value = parsed.value.fingerprint
  tunnelPort.value = parsed.value.tunnelPort
  autoJoinBusy = true
  joinText.value = ''
  try {
    await connectRelay()
  } finally {
    autoJoinBusy = false
  }
}

watch(joinText, (text) => {
  if (autoJoinBusy) return
  const raw = text.trim()
  if (!raw.startsWith('astroman://')) return
  if (autoJoinTimer) window.clearTimeout(autoJoinTimer)
  autoJoinTimer = window.setTimeout(() => {
    if (!autoJoinBusy && joinText.value.trim() === raw) void autoJoinAndConnect(raw)
  }, 250)
})

/* ---------- 接入 / 断开 ---------- */

/** 读取已保存的接入配置：重启后令牌仍在时可直接恢复在线 */
async function loadSavedSettings() {
  try {
    const saved = await api.clusterRelaySettings()
    savedSettings.value = saved
    autoAcceptEnabled.value = saved.agent.autoAccept
    autoReconnectEnabled.value = saved.agent.autoReconnect
    if (saved.agent.url) relayUrl.value = saved.agent.url
    if (saved.agent.orgId) orgId.value = saved.agent.orgId
    if (saved.agent.fingerprint) fingerprint.value = saved.agent.fingerprint
    if (saved.agent.tunnelPort) tunnelPort.value = saved.agent.tunnelPort
    tlsEnabled.value = saved.agent.tls
  } catch {
    /* 设置读取失败不影响手工接入 */
  }
}

async function onAutoAcceptChange(checked: boolean | string | number) {
  const enabled = Boolean(checked)
  autoAcceptEnabled.value = enabled
  try {
    await api.clusterRelaySettingsSet({ agentAutoAccept: enabled })
    message.success(enabled ? '已开启自动接受邀请' : '已关闭自动接受，邀请需本机确认')
  } catch (error) {
    message.error(`保存自动接受开关失败：${String(error)}`)
  }
}

async function onAutoReconnectChange(checked: boolean | string | number) {
  const enabled = Boolean(checked)
  autoReconnectEnabled.value = enabled
  try {
    await api.clusterRelaySettingsSet({ agentAutoReconnect: enabled })
    message.success(enabled ? '已开启断线自动重连' : '已关闭断线自动重连')
  } catch (error) {
    message.error(`保存自动重连开关失败：${String(error)}`)
  }
}

/** 用保存的设备令牌恢复在线；应用重启与断线共用 */
async function tryAutoConnect(silent = true) {
  if (autoBusy || connecting.value || connected.value || manualDisconnect) return
  const settings = savedSettings.value
  if (!settings?.agent.hasToken || !settings.agent.url || !settings.agent.orgId) return
  autoBusy = true
  connecting.value = true
  try {
    const next = await api.clusterRelayAgentAutoConnect()
    status.value = next
    if (next.state === 'connected') message.success('已使用保存的设备令牌自动恢复在线')
  } catch (error) {
    if (!silent) message.error(`自动恢复失败：${String(error)}`)
  } finally {
    connecting.value = false
    autoBusy = false
  }
}

/** 断线守候：8 秒节流重试，用户主动断开时不触发 */
async function agentAutoTick() {
  if (manualDisconnect || !autoReconnectEnabled.value || autoBusy || connecting.value) return
  if (connected.value) return
  await tryAutoConnect(true)
}

async function refreshStatus(showError = false) {
  statusLoading.value = true
  try {
    status.value = await api.clusterRelayAgentStatus()
  } catch (error) {
    if (showError) message.error(`读取接入状态失败：${String(error)}`)
  } finally {
    statusLoading.value = false
  }
}

async function connectRelay() {
  const url = relayUrl.value.trim()
  const org = orgId.value.trim()
  const plain = ticket.value.trim()
  if (!url) {
    message.warning('请填写中转地址')
    return
  }
  if (!org) {
    message.warning('请填写组织 ID')
    return
  }
  if (!plain) {
    message.warning('请填写登记票据')
    return
  }
  const payload: RelayAgentConnectPayload = {
    url,
    orgId: org,
    ticket: plain,
    fingerprint: fingerprint.value.trim() || null,
    tls: tlsEnabled.value,
    tunnelPort: Number(tunnelPort.value) || 8443,
  }
  manualDisconnect = false
  connecting.value = true
  try {
    localStorage.setItem(RELAY_AGENT_URL_KEY, url)
  } catch {
    /* 隐私模式忽略 */
  }
  try {
    const next = await api.clusterRelayAgentConnect(payload)
    status.value = next
    if (next.state === 'connected') {
      // 票据明文只用一次，接入成功后清空输入
      ticket.value = ''
      message.success('已接入组织，保持在线等待主控邀请')
      await loadSavedSettings()
    } else {
      message.error(next.lastError || '接入未能建立')
    }
  } catch (error) {
    message.error(`接入失败：${String(error)}`)
    await refreshStatus()
  } finally {
    connecting.value = false
  }
}

async function disconnectRelay() {
  manualDisconnect = true
  disconnecting.value = true
  try {
    status.value = await api.clusterRelayAgentDisconnect()
    message.info('已断开中转服务')
  } catch (error) {
    message.error(`断开失败：${String(error)}`)
    await refreshStatus()
  } finally {
    disconnecting.value = false
  }
}

function onAllowInviteChange(checked: boolean | string | number) {
  void toggleAllowInvite(Boolean(checked))
}

async function toggleAllowInvite(enabled: boolean) {
  allowInviteBusy.value = true
  try {
    status.value = await api.clusterRelayAgentAllowInvite(enabled)
  } catch (error) {
    message.error(`切换允许邀请失败：${String(error)}`)
    await refreshStatus()
  } finally {
    allowInviteBusy.value = false
  }
}

/* ---------- 邀请处理 ---------- */

function openConsent(invite: RelayInvite) {
  currentInvite.value = invite
  consentOpen.value = true
}

async function respondInvite(invite: RelayInvite, accept: boolean) {
  responding.value = true
  try {
    status.value = await api.clusterRelayAgentInviteRespond(invite.inviteId, accept)
    consentOpen.value = false
    currentInvite.value = null
    if (accept) message.success('已接受邀请，正在建立隧道并加入主控任务')
    else message.info('已拒绝本次邀请')
  } catch (error) {
    message.error(`${accept ? '接受' : '拒绝'}邀请失败：${String(error)}`)
  } finally {
    responding.value = false
  }
}

function acceptCurrent() {
  const invite = currentInvite.value
  if (!invite) return
  void respondInvite(invite, true)
}

function rejectCurrent() {
  const invite = currentInvite.value
  if (!invite) return
  void respondInvite(invite, false)
}

function fmtTime(ms: number | null | undefined): string {
  if (!ms) return '—'
  const date = new Date(ms)
  if (Number.isNaN(date.getTime())) return '—'
  return date.toLocaleString('zh-CN', { hour12: false })
}

/* ---------- 事件与生命周期 ---------- */

const unlisteners: UnlistenFn[] = []
let tickTimer: number | undefined
let autoTimer: number | undefined

onMounted(async () => {
  await refreshStatus()
  await loadSavedSettings()
  if (
    !connected.value &&
    autoReconnectEnabled.value &&
    savedSettings.value?.agent.hasToken
  ) {
    // 应用重启后设备令牌仍有效：进页面直接恢复在线
    await tryAutoConnect(true)
  }
  tickTimer = window.setInterval(() => {
    nowTick.value = Date.now()
  }, 1000)
  autoTimer = window.setInterval(agentAutoTick, AUTO_RETRY_MS)
  try {
    const offStatus = await listen<RelayAgentStatus>('cluster:relay-agent', (event) => {
      status.value = event.payload
      // 控制面重连/断开后邀请列表会清空，关闭已失效的弹窗
      const invite = currentInvite.value
      if (
        invite &&
        !(event.payload.invites ?? []).some(
          (item) => item.inviteId === invite.inviteId && item.status === 'pending',
        )
      ) {
        consentOpen.value = false
      }
    })
    if (typeof offStatus === 'function') unlisteners.push(offStatus)

    const offInvite = await listen<RelayInvite & { event?: string; message?: string }>(
      'cluster:relay-invite',
      (event) => {
        const payload = event.payload
        if (payload.event === 'tunnelClosed') {
          const detail = payload.message
          if (detail) message.warning(`公网隧道已断开：${detail}`)
          else message.info('公网隧道已断开，本次从节点会话已结束')
          void refreshStatus()
          return
        }
        if (!payload.inviteId) return
        if (payload.status === 'pending') {
          if (autoAcceptEnabled.value) {
            message.info(`已按设置自动接受邀请：${payload.name || payload.jobId}`)
            void respondInvite(payload, true)
            return
          }
          openConsent(payload)
          return
        }
        // 当前弹窗对应的邀请被取消/超时/处理时，同步状态并关闭弹窗
        if (currentInvite.value?.inviteId === payload.inviteId) {
          currentInvite.value = { ...currentInvite.value, ...payload }
          if (payload.status !== 'pending') {
            consentOpen.value = false
            if (payload.status === 'cancelled') message.info('邀请已被主控取消')
            else if (payload.status === 'timeout') message.warning('邀请已过期')
          }
        }
      },
    )
    if (typeof offInvite === 'function') unlisteners.push(offInvite)
  } catch (error) {
    console.error('relay agent 事件监听失败', error)
  }
})

onBeforeUnmount(() => {
  for (const off of unlisteners) off()
  if (tickTimer) window.clearInterval(tickTimer)
  if (autoTimer) window.clearInterval(autoTimer)
  if (autoJoinTimer) window.clearTimeout(autoJoinTimer)
})
</script>

<template>
  <section class="fm-card panel">
    <header class="panel-head">
      <div class="panel-title">
        <h3>公网接入</h3>
        <span class="panel-sub">
          粘贴主控发来的加入串即可登记；本机逐台确认后才会参与压测
        </span>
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
        <span><b>1</b> 粘贴加入串</span>
        <span><b>2</b> 自动接入</span>
        <span><b>3</b> 接受邀请</span>
        <span class="steps-hint">令牌会加密保存，重启 / 断线后自动恢复</span>
      </div>
      <div class="join-field">
        <span class="field-label">加入串（粘贴后自动解析并接入）</span>
        <a-textarea
          v-model:value="joinText"
          :rows="3"
          :disabled="formLocked"
          placeholder="astroman://relay?url=relay.example.com:443&org=...&ticket=..."
        />
        <div class="join-actions">
          <a-button size="small" :disabled="formLocked" @click="parseJoinString(joinText)">
            仅解析并填入
          </a-button>
          <span v-if="savedSettings?.agent.hasToken" class="saved-hint">
            <a-tag color="green">设备令牌已保存</a-tag>
            重启后自动恢复在线
          </span>
        </div>
      </div>
      <div class="field-grid agent-grid">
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
          <span class="field-label">组织 ID</span>
          <a-input v-model:value="orgId" placeholder="加入串里的 org" :disabled="formLocked" />
        </label>
        <label class="field">
          <span class="field-label">登记票据</span>
          <a-input-password
            v-model:value="ticket"
            placeholder="一次性票据（同进程重连可留空）"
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
      <div class="field-grid agent-grid second">
        <label class="field fingerprint-field">
          <span class="field-label">证书指纹（可选，自签证书必填）</span>
          <a-input
            v-model:value="fingerprint"
            placeholder="SHA-256"
            allow-clear
            :disabled="formLocked"
          />
        </label>
      </div>
      <div class="switch-row">
        <label class="tls-switch">
          <a-switch v-model:checked="tlsEnabled" :disabled="formLocked" />
          <span>使用 TLS</span>
        </label>
        <label class="tls-switch">
          <a-switch
            :checked="status?.allowInvite ?? false"
            :loading="allowInviteBusy"
            :disabled="!connected"
            size="small"
            @change="onAllowInviteChange"
          />
          <span>允许被邀请</span>
        </label>
        <label class="tls-switch" title="开启后收到邀请不再弹窗确认，直接接受并加入">
          <a-switch
            v-model:checked="autoAcceptEnabled"
            size="small"
            @change="onAutoAcceptChange"
          />
          <span>自动接受邀请</span>
        </label>
        <label class="tls-switch" title="控制连接断开后按 8 秒间隔自动恢复在线">
          <a-switch
            v-model:checked="autoReconnectEnabled"
            size="small"
            @change="onAutoReconnectChange"
          />
          <span>断线自动重连</span>
        </label>
        <span class="row-spacer" />
        <a-space>
          <a-button
            v-if="!connected"
            type="primary"
            :loading="connecting"
            :disabled="disconnecting"
            @click="connectRelay"
          >
            接入
          </a-button>
          <a-button v-else danger :loading="disconnecting" @click="disconnectRelay">
            断开
          </a-button>
        </a-space>
      </div>

      <div class="agent-meta">
        <span class="meta-item"><i>relayId</i><b class="mono">{{ status?.relayId || '—' }}</b></span>
        <span class="meta-item"><i>deviceId</i><b class="mono">{{ status?.deviceId || '—' }}</b></span>
        <span class="meta-item"><i>orgId</i><b class="mono">{{ status?.orgId || '—' }}</b></span>
        <span class="meta-item"><i>接入时间</i><b>{{ fmtTime(status?.connectedAt) }}</b></span>
        <span v-if="activeJob" class="meta-item">
          <i>进行中任务</i><b class="mono">{{ activeJob }}</b>
        </span>
      </div>
      <p v-if="status?.lastError" class="error-line">最近错误：{{ status.lastError }}</p>
    </div>
  </section>

  <section class="fm-card panel">
    <header class="panel-head">
      <div class="panel-title">
        <h3>邀请</h3>
        <span class="panel-sub">只有在本机确认后，主控才能通过隧道下发任务</span>
      </div>
      <div class="panel-actions">
        <a-tag v-if="pendingInvites.length" color="blue">待确认 {{ pendingInvites.length }}</a-tag>
      </div>
    </header>
    <div class="panel-body">
      <a-table
        v-if="invites.length"
        size="small"
        :columns="[
          { title: '任务', key: 'name', width: 220 },
          { title: '主控', key: 'master', width: 140 },
          { title: '目标', key: 'target', width: 240 },
          { title: '并发', key: 'concurrency', width: 90 },
          { title: '状态', key: 'status', width: 100 },
          { title: '有效期', key: 'expiresAt', width: 170 },
          { title: '操作', key: 'action', width: 140 },
        ]"
        :data-source="invites"
        :pagination="false"
        row-key="inviteId"
      >
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'name'">
            <div class="device-name">{{ record.name }}</div>
            <div class="mono muted-line">{{ record.jobId }}</div>
          </template>
          <template v-else-if="column.key === 'master'">{{ record.masterName || '—' }}</template>
          <template v-else-if="column.key === 'target'">
            <span class="mono">{{ record.target || '—' }}</span>
          </template>
          <template v-else-if="column.key === 'concurrency'">{{ record.concurrency ?? '—' }}</template>
          <template v-else-if="column.key === 'status'">
            <a-tag :color="inviteStatusColor(record)">{{ inviteStatusText(record) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'expiresAt'">
            {{ fmtTime(record.expiresAt) }}
          </template>
          <template v-else-if="column.key === 'action'">
            <a-space v-if="record.status === 'pending'">
              <a-button
                size="small"
                type="primary"
                :loading="responding"
                :disabled="!connected"
                @click="respondInvite(record, true)"
              >
                接受
              </a-button>
              <a-button
                size="small"
                :disabled="!connected || responding"
                @click="respondInvite(record, false)"
              >
                拒绝
              </a-button>
            </a-space>
            <span v-else class="muted-line">—</span>
          </template>
        </template>
      </a-table>
      <div v-else class="pool-empty">
        暂无邀请。接入后保持在线，主控在设备池勾选你并发起邀请即可。
      </div>
      <p v-if="recentInvites.length" class="muted-line recent-line">
        最近处理：{{ recentInvites.length }} 条；仅保留最近 20 条记录。
      </p>
    </div>
  </section>

  <a-modal
    v-model:open="consentOpen"
    title="收到公网压测邀请"
    :mask-closable="false"
    :closable="!responding"
    :footer="null"
    width="480px"
  >
    <div v-if="currentInvite" class="consent">
      <p class="consent-tip">
        主控希望借用本机算力执行压测。接受后本机会建立加密隧道并加入对方任务；
        拒绝不会产生任何连接。
      </p>
      <a-descriptions :column="1" size="small" bordered>
        <a-descriptions-item label="任务">{{ currentInvite.name }}</a-descriptions-item>
        <a-descriptions-item label="主控">{{ currentInvite.masterName || '—' }}</a-descriptions-item>
        <a-descriptions-item label="目标">
          <span class="mono">{{ currentInvite.target || '—' }}</span>
        </a-descriptions-item>
        <a-descriptions-item label="总并发">
          {{ currentInvite.concurrency ?? '—' }}
        </a-descriptions-item>
        <a-descriptions-item v-if="currentInvite.durationSec" label="计划时长">
          {{ currentInvite.durationSec }} 秒
        </a-descriptions-item>
        <a-descriptions-item label="剩余确认时间">
          <b :class="{ 'danger-text': consentRemain <= 15 }">{{ consentRemain }} 秒</b>
        </a-descriptions-item>
      </a-descriptions>
      <div class="consent-actions">
        <a-button :disabled="responding || !connected" @click="rejectCurrent">拒绝</a-button>
        <a-button
          type="primary"
          :loading="responding"
          :disabled="consentRemain <= 0 || !connected"
          @click="acceptCurrent"
        >
          接受并加入
        </a-button>
      </div>
    </div>
  </a-modal>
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

.join-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-bottom: 14px;
}

.field-grid {
  display: grid;
  gap: 12px;
  align-items: start;
}

.agent-grid {
  grid-template-columns: minmax(200px, 1.3fr) minmax(180px, 1fr) minmax(200px, 1.15fr) 112px;
}

.agent-grid.second {
  grid-template-columns: minmax(260px, 1fr) minmax(0, 2fr);
  margin-top: 12px;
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
  .agent-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .agent-grid.second {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 640px) {
  .agent-grid {
    grid-template-columns: minmax(0, 1fr);
  }
  .relay-steps .steps-hint {
    margin-left: 0;
  }
}

.join-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 4px;
}

.saved-hint {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  color: var(--fm-muted);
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

.agent-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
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

.allow-switch {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.error-line {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--fm-danger);
}

.device-name {
  font-size: 12.5px;
  color: var(--fm-text);
}

.muted-line {
  font-size: 11px;
  color: var(--fm-muted);
}

.danger-text {
  color: var(--fm-danger);
}

.recent-line {
  margin: 8px 0 0;
}

.pool-empty {
  padding: 18px 0;
  font-size: 12.5px;
  color: var(--fm-muted);
}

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

.consent-tip {
  margin: 0 0 12px;
  font-size: 12.5px;
  line-height: 1.7;
  color: var(--fm-text-2);
}

.consent-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 16px;
}

.w-full {
  width: 100%;
}
</style>
