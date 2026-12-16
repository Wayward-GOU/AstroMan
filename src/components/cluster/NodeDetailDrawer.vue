<script setup lang="ts">
import { computed } from 'vue'
import type { ClusterNodeInfo, NodeEvent } from '../../types/cluster'

const props = defineProps<{
  open: boolean
  node: ClusterNodeInfo | null
}>()

const emit = defineEmits<{
  (event: 'update:open', value: boolean): void
}>()

const facts = computed(() => props.node?.facts ?? null)
const isRelay = computed(() => props.node?.transport === 'relay')

function fmt(value: number | null | undefined, digits = 1): string {
  if (value == null || !Number.isFinite(Number(value))) return '—'
  return Number(value).toFixed(digits)
}

function fmtInt(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(Number(value))) return '—'
  return Math.round(Number(value)).toLocaleString()
}

function fmtTime(ms: number | null | undefined): string {
  if (!ms) return '—'
  return new Date(ms).toLocaleString('zh-CN', { hour12: false })
}

function osText(): string {
  const item = facts.value
  if (!item) return '未上报'
  const system = [item.os, item.osVersion].filter(Boolean).join(' ')
  return system || '未上报'
}

function archText(): string {
  const item = facts.value
  if (!item) return '未上报'
  return item.arch || '未上报'
}

function ipsText(): string {
  const item = facts.value
  if (!item?.ips?.length) return '未上报'
  return item.ips.join('、')
}

function configText(): string {
  const item = facts.value
  if (!item) return '未上报'
  const parts = [`${item.cores} 核`, `${fmt(item.memGb, 0)} GB`]
  if (item.budget > 0) parts.push(`预算 ${fmtInt(item.budget)}`)
  return parts.join(' · ')
}

function capacityText(): string {
  const capacity = props.node?.capacity
  if (!capacity) return '未上报'
  const limit = limitSourceText(capacity.limitedBy)
  const suffix = limit === '未上报' ? '' : ` · 受限 ${limit}`
  return `${capacity.cores} 核 · ${fmt(capacity.memGb, 0)} GB · 预算 ${fmtInt(capacity.machineLimit)}${suffix}`
}

function limitSourceText(value: string | null | undefined): string {
  switch ((value || '').trim()) {
    case 'cpu':
      return 'CPU'
    case 'mem':
      return '内存'
    case 'fd':
      return '文件句柄'
    case 'probe':
      return '能力检测'
    case 'manual':
      return '手动设置'
    case 'config':
      return '节点配置'
    default:
      return '未上报'
  }
}

function budgetLimitText(): string {
  return limitSourceText(props.node?.capacity?.limitedBy || facts.value?.limitedBy)
}

function shortId(value: string | null | undefined): string {
  if (!value) return '未上报'
  return value.length > 16 ? `${value.slice(0, 8)}…${value.slice(-4)}` : value
}

function copy(text: string) {
  void navigator.clipboard?.writeText(text)
}

function clockText(): string {
  const node = props.node
  if (!node || node.clockOffsetMs == null) return '—'
  const offset = `${node.clockOffsetMs >= 0 ? '+' : ''}${fmt(node.clockOffsetMs)}`
  const uncertainty = node.clockUncertaintyMs == null ? '' : ` ±${fmt(node.clockUncertaintyMs)}`
  const drift = node.clockDriftMs == null ? '' : `，漂移 ${fmt(node.clockDriftMs)}`
  return `${offset}${uncertainty} ms${drift}`
}

function healthText(): string {
  const health = props.node?.health
  if (!health) return '—'
  return `${health.state} · 收到 ${health.received}/${health.expected} 秒`
}

function eventKindText(kind: string): string {
  const table: Record<string, string> = {
    joined: '接入',
    preparing: '下发配置',
    preflight: '预检',
    ready: '就绪',
    running: '开跑',
    firstSample: '首条采样',
    done: '结束',
    lost: '失联',
    left: '离开',
    rejected: '拒绝',
  }
  return table[kind] ?? kind
}

const events = computed<NodeEvent[]>(() => props.node?.events ?? [])
</script>

<template>
  <a-drawer
    :open="open"
    :width="560"
    title="节点详情"
    placement="right"
    @close="emit('update:open', false)"
  >
    <div v-if="node" class="node-detail">
      <section class="nd-section">
        <h4>身份信息</h4>
        <div class="nd-grid">
          <div class="nd-item">
            <span>节点编号</span>
            <b class="mono nd-copy" :title="facts?.nodeNo || ''" @click="copy(facts?.nodeNo || '')">
              {{ facts?.nodeNo || '未上报' }}
            </b>
          </div>
          <div class="nd-item">
            <span>节点名称</span>
            <b>{{ node.name }}</b>
          </div>
          <div class="nd-item">
            <span>角色</span>
            <b>{{ node.role === 'master' ? '主节点' : '从节点' }}</b>
          </div>
          <div class="nd-item">
            <span>运行形态</span>
            <b>{{ facts?.runtime === 'headless' ? '通用包（无界面）' : facts?.runtime ? '桌面客户端' : '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>信任级别</span>
            <b>{{ facts?.trustLevel === 'borrowed' ? '借用设备' : facts?.trustLevel ? '自有设备' : '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>设备指纹</span>
            <b class="mono nd-copy" :title="node.deviceId || ''" @click="copy(node.deviceId || '')">
              {{ shortId(node.deviceId) }}
            </b>
          </div>
          <div class="nd-item">
            <span>主机名</span>
            <b>{{ facts?.hostName || '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>内网 IP</span>
            <b class="mono nd-copy" @click="copy(facts?.ips?.join(', ') || '')">{{ ipsText() }}</b>
          </div>
          <div class="nd-item">
            <span>连接地址</span>
            <b class="mono">{{ node.addr || '—' }}</b>
          </div>
          <div class="nd-item">
            <span>操作系统</span>
            <b>{{ osText() }}</b>
          </div>
          <div class="nd-item">
            <span>架构</span>
            <b class="mono">{{ archText() }}</b>
          </div>
          <div class="nd-item">
            <span>软件版本</span>
            <b class="mono">{{ facts?.appVersion || '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>CPU 型号</span>
            <b :title="facts?.cpuBrand || ''">{{ facts?.cpuBrand || '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>内核版本</span>
            <b class="mono">{{ facts?.kernelVersion || '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>默认网关</span>
            <b class="mono">{{ facts?.gateway || '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>服务管理</span>
            <b class="mono">{{ facts?.serviceManager || '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>容器</span>
            <b class="mono">
              {{ facts?.container?.engine ? `${facts.container.engine}${facts.container.containerId ? ' · ' + facts.container.containerId : ''}` : '非容器 / 未上报' }}
            </b>
          </div>
          <div class="nd-item">
            <span>节点标签</span>
            <b>{{ facts?.labels?.length ? facts.labels.join('、') : '无' }}</b>
          </div>
          <div class="nd-item">
            <span>网卡地址</span>
            <b class="mono nd-copy" :title="facts?.interfaces?.map((i) => i.ip).join(', ') || ''" @click="copy(facts?.interfaces?.map((i) => i.ip).join(', ') || '')">
              {{ facts?.interfaces?.length ? `${facts.interfaces.length} 个地址` : '未上报' }}
            </b>
          </div>
          <div class="nd-item">
            <span>链路</span>
            <b>
              <span class="nd-tag" :class="isRelay ? 'relay' : 'lan'">
                {{ isRelay ? '公网 relay' : '局域网' }}
              </span>
              <span v-if="node.relayId" class="mono nd-relay">#{{ node.relayId }}</span>
            </b>
          </div>
        </div>
      </section>

      <section class="nd-section">
        <h4>算力与分配</h4>
        <div class="nd-grid">
          <div class="nd-item">
            <span>节点配置</span>
            <b>{{ configText() }}</b>
          </div>
          <div class="nd-item">
            <span>能力上报</span>
            <b>{{ capacityText() }}</b>
          </div>
          <div class="nd-item">
            <span>分配并发</span>
            <b class="mono">{{ fmtInt(node.concurrent) }} / 上限 {{ fmtInt(node.quota) }}</b>
          </div>
          <div class="nd-item">
            <span>VU 区间</span>
            <b class="mono">{{ node.vuStart }} ~ {{ node.vuStart + node.vuCount }}</b>
          </div>
          <div class="nd-item">
            <span>权重</span>
            <b class="mono">{{ fmt(node.weight, 2) }}</b>
          </div>
          <div class="nd-item">
            <span>文件句柄上限</span>
            <b class="mono">{{ facts?.fdLimit ? fmtInt(facts.fdLimit) : '未上报' }}</b>
          </div>
          <div class="nd-item">
            <span>预算受限</span>
            <b>{{ budgetLimitText() }}</b>
          </div>
        </div>
      </section>

      <section class="nd-section">
        <h4>运行资源</h4>
        <div class="nd-grid">
          <div class="nd-item">
            <span>整机 CPU</span>
            <b class="mono">{{ fmt(node.hostCpuPercent) }}%（峰值 {{ fmt(node.peakHostCpuPercent) }}%）</b>
          </div>
          <div class="nd-item">
            <span>整机内存</span>
            <b class="mono">{{ fmt(node.hostMemPercent) }}%（峰值 {{ fmt(node.peakHostMemPercent) }}%）</b>
          </div>
          <div class="nd-item">
            <span>进程 CPU</span>
            <b class="mono">{{ fmt(node.cpu) }}%</b>
          </div>
          <div class="nd-item">
            <span>进程内存</span>
            <b class="mono">{{ node.memMb ? `${fmtInt(node.memMb)} MB` : '—' }}</b>
          </div>
          <div class="nd-item">
            <span>网卡速率</span>
            <b class="mono">
              ↓{{ fmt(node.netRxKbps) }} / ↑{{ fmt(node.netTxKbps) }} KB/s
            </b>
          </div>
          <div class="nd-item">
            <span>线程 / 负载</span>
            <b class="mono">{{ fmtInt(node.threads) }} / {{ fmt(node.load1, 2) }}</b>
          </div>
          <div class="nd-item">
            <span>QPS 当前 / 峰值</span>
            <b class="mono">{{ fmt(node.qps) }} / {{ fmt(node.peakQps) }}</b>
          </div>
          <div class="nd-item">
            <span>并发峰值</span>
            <b class="mono">{{ fmtInt(node.peakConcurrent) }}</b>
          </div>
        </div>
      </section>

      <section class="nd-section">
        <h4>链路与时钟</h4>
        <div class="nd-grid">
          <div class="nd-item">
            <span>时钟偏移</span>
            <b class="mono">{{ clockText() }}</b>
          </div>
          <div class="nd-item">
            <span>最近复测</span>
            <b class="mono">{{ fmtTime(node.clockRecheckAt) }}</b>
          </div>
          <div class="nd-item">
            <span>重连次数</span>
            <b class="mono">{{ node.resumeCount ?? 0 }}</b>
          </div>
          <div class="nd-item">
            <span>最近心跳</span>
            <b class="mono">{{ fmtTime(node.lastSeenAt) }}</b>
          </div>
          <div class="nd-item">
            <span>加入时间</span>
            <b class="mono">{{ fmtTime(node.joinedAt) }}</b>
          </div>
          <div class="nd-item">
            <span>丢弃采样</span>
            <b class="mono">{{ fmtInt(node.droppedSamples) }}</b>
          </div>
        </div>
      </section>

      <section class="nd-section">
        <h4>采集健康</h4>
        <div class="nd-grid">
          <div class="nd-item">
            <span>状态</span>
            <b>{{ healthText() }}</b>
          </div>
          <div class="nd-item">
            <span>首条采样</span>
            <b class="mono">{{ fmtTime(node.health?.firstSampleMs) }}</b>
          </div>
          <div class="nd-item">
            <span>最近采样</span>
            <b class="mono">{{ fmtTime(node.health?.lastSampleMs) }}</b>
          </div>
          <div class="nd-item">
            <span>缺口</span>
            <b class="mono">{{ node.health?.gapSec ?? 0 }}s</b>
          </div>
          <div v-if="node.error" class="nd-item nd-wide">
            <span>错误</span>
            <b class="nd-error">{{ node.error }}</b>
          </div>
          <div v-if="node.missingVars?.length" class="nd-item nd-wide">
            <span>缺失变量</span>
            <b class="nd-error">{{ node.missingVars.join('、') }}</b>
          </div>
        </div>
      </section>

      <section class="nd-section">
        <h4>调度时间线</h4>
        <div v-if="!events.length" class="nd-empty">暂无事件</div>
        <ul v-else class="nd-timeline">
          <li v-for="(item, index) in events" :key="`${item.at}-${index}`">
            <span class="nd-time mono">{{ fmtTime(item.at) }}</span>
            <span class="nd-kind">{{ eventKindText(item.kind) }}</span>
            <span v-if="item.detail" class="nd-detail">{{ item.detail }}</span>
          </li>
        </ul>
      </section>
    </div>
    <div v-else class="nd-empty">请选择节点</div>
  </a-drawer>
</template>

<style scoped>
.node-detail {
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.nd-section h4 {
  margin: 0 0 10px;
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text-2);
  letter-spacing: 0.02em;
}

.nd-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px 18px;
}

.nd-item {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.nd-item span {
  font-size: 12px;
  color: var(--fm-muted);
}

.nd-item b {
  font-size: 13px;
  font-weight: 500;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.nd-wide {
  grid-column: 1 / -1;
}

.nd-copy {
  cursor: pointer;
}

.nd-copy:hover {
  color: var(--fm-primary);
}

.nd-tag {
  display: inline-flex;
  align-items: center;
  padding: 0 6px;
  height: 18px;
  border-radius: var(--fm-radius-sm);
  font-size: 11px;
}

.nd-tag.lan {
  background: color-mix(in srgb, var(--fm-primary) 12%, transparent);
  color: var(--fm-primary);
}

.nd-tag.relay {
  background: color-mix(in srgb, var(--fm-warning) 14%, transparent);
  color: var(--fm-warning);
}

.nd-relay {
  margin-left: 6px;
  font-size: 12px;
  color: var(--fm-muted);
}

.nd-error {
  color: var(--fm-danger);
  white-space: normal;
}

.nd-empty {
  font-size: 12px;
  color: var(--fm-muted);
}

.nd-timeline {
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.nd-timeline li {
  display: grid;
  grid-template-columns: 92px 72px 1fr;
  gap: 8px;
  font-size: 12px;
  align-items: baseline;
}

.nd-time {
  color: var(--fm-muted);
}

.nd-kind {
  color: var(--fm-text);
}

.nd-detail {
  color: var(--fm-text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
