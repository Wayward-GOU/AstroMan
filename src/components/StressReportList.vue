<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { usePageActive } from '@/composables/usePageActive'
import { message, Modal } from 'ant-design-vue'
import {
  FundProjectionScreenOutlined,
  ArrowRightOutlined,
  DeleteOutlined,
  SwapOutlined,
} from '@ant-design/icons-vue'
import { formatDateTime } from '@/utils/datetime'
import * as api from '@/api'
import type { StressReport } from '@/types/models'

const router = useRouter()
const reports = ref<StressReport[]>([])
const loading = ref(true)

/** 报告展示标题：用户标题为空时回退到计划名称 */
function reportTitle(report: StressReport) {
  return report.title?.trim() || report.planName
}
/** 仅看集群报告（v1.1.2 第二批） */
const clusterOnly = ref(false)

const visibleReports = computed(() =>
  clusterOnly.value ? reports.value.filter((item) => item.isCluster) : reports.value,
)

/** 列表分页：报告数量多时不再一次性渲染 200 张卡片 */
const page = ref(1)
const pageSize = ref(20)
const pagedReports = computed(() => {
  const start = (page.value - 1) * pageSize.value
  return visibleReports.value.slice(start, start + pageSize.value)
})

watch(clusterOnly, () => {
  page.value = 1
})
watch(visibleReports, (list) => {
  const maxPage = Math.max(1, Math.ceil(list.length / pageSize.value))
  page.value = Math.min(page.value, maxPage)
})

async function load() {
  loading.value = true
  try {
    reports.value = await api.reportList(200)
  } catch (error) {
    message.error(String(error))
  } finally {
    loading.value = false
  }
}

usePageActive(() => {
  void load()
})
defineExpose({ reload: load })

const stats = computed(() => {
  const total = reports.value.length
  const requests = reports.value.reduce((sum, item) => sum + item.totalRequests, 0)
  const success = reports.value.reduce((sum, item) => sum + item.successCount, 0)
  return { total, requests, rate: requests > 0 ? (success / requests) * 100 : 0 }
})

function fmtTime(ts: number) {
  return formatDateTime(ts)
}

function fmtNum(value: number, digits = 1) {
  return value >= 1000 ? value.toFixed(0) : value.toFixed(digits)
}

/** 列表风险标签（3.4.1）：与详情页 findings 同源条件，映射 P0 / P1 */
interface RiskTag {
  label: string
  tone: 'p0' | 'p1' | 'info'
}

function riskTags(report: StressReport): RiskTag[] {
  const tags: RiskTag[] = []
  if (report.errorRate > 5) tags.push({ label: 'P0 稳定性', tone: 'p0' })
  else if (report.errorRate > 1) tags.push({ label: 'P1 错误', tone: 'p1' })
  if (report.avgRt > 0 && report.p99Rt / report.avgRt >= 3) tags.push({ label: 'P1 长尾', tone: 'p1' })
  else if (report.avgRt > 0 && report.p99Rt / report.avgRt >= 2) tags.push({ label: '长尾观察', tone: 'info' })
  if (report.apdex < 0.7) tags.push({ label: 'P1 体验', tone: 'p1' })
  if (report.status === 'stopped') tags.push({ label: '手动停止', tone: 'info' })
  return tags
}

/** 释放字节数展示，删除报告后用于提示实际回收的空间 */
function fmtSize(bytes: number): string {
  if (!bytes) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  return `${value.toFixed(unit === 0 || value >= 100 ? 0 : 1)} ${units[unit]}`
}

function remove(report: StressReport) {
  Modal.confirm({
    title: `删除报告「${reportTitle(report)}」？`,
    content: '报告以及对应的每秒采样与错误明细都会被删除，无法恢复。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      const result = await api.reportDelete(report.id)
      selectedIds.value = selectedIds.value.filter((id) => id !== report.id)
      await load()
      const freed = result.freedBytes > 0 ? `，释放 ${fmtSize(result.freedBytes)}` : ''
      message.success(`已删除${freed}`)
      if (result.compactError) {
        message.warning(`数据库压缩未完成：${result.compactError}`)
      }
    },
  })
}

/* ---------- 对比 ---------- */
const selectedIds = ref<number[]>([])
const compareOpen = ref(false)

function toggleSelect(id: number, checked: boolean) {
  if (checked) {
    if (selectedIds.value.length >= 4) {
      message.warning('最多选择 4 份报告对比')
      return
    }
    selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

const compareReports = computed(() =>
  selectedIds.value
    .map((id) => reports.value.find((item) => item.id === id))
    .filter((item): item is StressReport => Boolean(item)),
)

function compareMetricRows() {
  const list = compareReports.value
  if (!list.length) return []
  const percent = (value: number) => `${value.toFixed(1)}%`
  const ms = (value: number) => `${fmtNum(value)} ms`
  return [
    { label: '总请求', values: list.map((item) => item.totalRequests.toLocaleString()) },
    { label: '成功率', values: list.map((item) => percent(100 - item.errorRate)) },
    { label: '错误率', values: list.map((item) => percent(item.errorRate)) },
    { label: '平均延迟', values: list.map((item) => ms(item.avgRt)) },
    { label: 'P95', values: list.map((item) => ms(item.p95Rt)) },
    { label: 'P99', values: list.map((item) => ms(item.p99Rt)) },
    { label: '平均 QPS', values: list.map((item) => fmtNum(item.avgQps)) },
    { label: '最大 QPS', values: list.map((item) => fmtNum(item.maxQps)) },
    {
      label: '峰值 QPS',
      values: list.map((item) => (item.peakQps ? fmtNum(item.peakQps) : '—')),
    },
    { label: 'APDEX', values: list.map((item) => item.apdex.toFixed(3)) },
    { label: '并发', values: list.map((item) => String(item.concurrency)) },
    { label: '状态', values: list.map((item) => (item.status === 'stopped' ? '已停止' : '已完成')) },
    { label: '时间', values: list.map((item) => fmtTime(item.createdAt)) },
  ]
}
</script>

<template>
  <div class="report-history">
    <div class="history-head">
      <div class="history-stats">
        <span><b>{{ stats.total }}</b> 份报告</span>
        <span>累计请求 <b>{{ stats.requests.toLocaleString() }}</b></span>
        <span>整体成功率 <b>{{ stats.rate.toFixed(1) }}%</b></span>
      </div>
      <div class="history-actions">
        <a-checkbox v-model:checked="clusterOnly">仅集群</a-checkbox>
        <a-button size="small" :disabled="selectedIds.length < 2" @click="compareOpen = true">
          <SwapOutlined /> 对比{{ selectedIds.length ? `（${selectedIds.length}）` : '' }}
        </a-button>
      </div>
    </div>

    <a-spin :spinning="loading">
      <div v-if="visibleReports.length" class="report-list">
        <div v-for="report in pagedReports" :key="report.id" class="fm-card report-card">
          <div class="report-head">
            <div class="report-title">
              <a-checkbox
                :checked="selectedIds.includes(report.id)"
                @change="toggleSelect(report.id, !selectedIds.includes(report.id))"
              />
              <span class="status-dot" :class="{ stopped: report.status === 'stopped' }" />
              <span class="name">{{ reportTitle(report) }}</span>
              <span class="status-pill" :class="{ stopped: report.status === 'stopped' }">
                {{ report.status === 'stopped' ? '已停止' : '已完成' }}
              </span>
              <span v-if="report.isCluster" class="cluster-pill">集群</span>
              <span
                v-for="tag in riskTags(report)"
                :key="tag.label"
                class="risk-tag"
                :class="tag.tone"
                >{{ tag.label }}</span
              >
            </div>
            <div class="report-time">{{ fmtTime(report.createdAt) }}</div>
          </div>

          <div class="report-metrics">
            <div class="metric">
              <span class="m-label">总请求</span>
              <span class="m-value mono">{{ report.totalRequests.toLocaleString() }}</span>
            </div>
            <div class="metric">
              <span class="m-label">成功率</span>
              <span class="m-value mono good">{{ (100 - report.errorRate).toFixed(1) }}<i>%</i></span>
            </div>
            <div class="metric">
              <span class="m-label">平均延迟</span>
              <span class="m-value mono">{{ fmtNum(report.avgRt) }}<i>ms</i></span>
            </div>
            <div class="metric">
              <span class="m-label">P95</span>
              <span class="m-value mono warn">{{ fmtNum(report.p95Rt) }}<i>ms</i></span>
            </div>
            <div class="metric">
              <span class="m-label">平均 QPS</span>
              <span class="m-value mono">{{ fmtNum(report.avgQps) }}</span>
            </div>
            <div class="metric">
              <span class="m-label">峰值 QPS</span>
              <span class="m-value mono">
                {{ report.peakQps ? fmtNum(report.peakQps) : '—' }}
              </span>
            </div>
            <div class="metric">
              <span class="m-label">APDEX</span>
              <span class="m-value mono">{{ report.apdex.toFixed(3) }}</span>
            </div>
            <div class="metric">
              <span class="m-label">并发</span>
              <span class="m-value mono">{{ report.concurrency }}</span>
            </div>
          </div>

          <div class="report-foot">
            <span class="error-note" :class="{ bad: report.errorCount > 0 }">
              {{
                report.errorCount > 0
                  ? `失败 ${report.errorCount} 次 · 错误率 ${report.errorRate.toFixed(1)}%`
                  : '全部请求成功'
              }}
            </span>
            <div class="report-actions">
              <a-button
                size="small"
                type="text"
                danger
                title="删除报告"
                :aria-label="`删除报告 ${reportTitle(report)}`"
                @click="remove(report)"
              ><DeleteOutlined /></a-button>
              <a-button size="small" @click="router.push(`/reports/${report.id}`)">
                查看详情<ArrowRightOutlined />
              </a-button>
            </div>
          </div>
        </div>
      </div>

      <div v-else-if="!loading" class="fm-card empty">
        <div class="empty-icon"><FundProjectionScreenOutlined /></div>
        <div class="empty-title">{{ clusterOnly ? '还没有集群压测报告' : '还没有压测报告' }}</div>
        <div class="empty-desc">
          {{
            clusterOnly
              ? '取消「仅集群」筛选可查看单机压测报告。'
              : '完成一次压测后，吞吐、延迟分位与错误明细会自动出现在这里。'
          }}
        </div>
      </div>

      <a-pagination
        v-if="visibleReports.length > pageSize"
        v-model:current="page"
        :page-size="pageSize"
        :total="visibleReports.length"
        size="small"
        show-less-items
        class="report-pager"
      />
    </a-spin>

    <a-modal v-model:open="compareOpen" title="压测报告对比" :footer="null" width="860px">
      <div v-if="compareReports.length" class="compare-table">
        <div class="compare-row compare-head">
          <span class="compare-label">指标</span>
          <span v-for="report in compareReports" :key="report.id" class="compare-col">
            <b>{{ reportTitle(report) }}</b>
            <i>{{ fmtTime(report.createdAt) }}</i>
          </span>
        </div>
        <div v-for="row in compareMetricRows()" :key="row.label" class="compare-row">
          <span class="compare-label">{{ row.label }}</span>
          <span v-for="(value, index) in row.values" :key="index" class="compare-col mono">{{ value }}</span>
        </div>
        <div class="compare-tip">勾选报告卡片左上角即可加入对比，最多 4 份。</div>
      </div>
    </a-modal>
  </div>
</template>

<style scoped>
.report-history {
  margin-top: 20px;
}
.history-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-bottom: 10px;
  margin-bottom: 12px;
  border-bottom: 1px solid var(--fm-border);
}
.history-stats {
  display: flex;
  gap: 18px;
  font-size: 11.5px;
  color: var(--fm-muted);
}
.history-stats b {
  color: var(--fm-text);
  font-weight: 600;
}
.history-actions {
  display: flex;
  align-items: center;
  gap: 12px;
}
.report-list {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.report-card {
  padding: 16px 18px;
  transition: border-color 0.18s;
}
.report-pager {
  margin-top: 14px;
  text-align: right;
}
.report-card:hover {
  border-color: var(--fm-border-strong);
}
.report-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.report-title {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}
.status-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--fm-success);
  flex-shrink: 0;
}
.status-dot.stopped {
  background: var(--fm-warning);
}
.name {
  font-size: 14px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.status-pill {
  font-size: 10px;
  padding: 1px 8px;
  border-radius: 999px;
  background: var(--fm-success-soft);
  color: var(--fm-success);
  flex-shrink: 0;
}
.status-pill.stopped {
  background: var(--fm-warning-soft);
  color: var(--fm-warning);
}
.cluster-pill {
  font-size: 10px;
  padding: 1px 7px;
  border-radius: 3px;
  border: 1px solid var(--fm-primary);
  color: var(--fm-primary);
  flex-shrink: 0;
}
.risk-tag {
  font-size: 10px;
  padding: 1px 7px;
  border-radius: 3px;
  border: 1px solid var(--fm-border);
  color: var(--fm-muted);
  flex-shrink: 0;
}
.risk-tag.p0 {
  color: var(--fm-danger);
  border-color: var(--fm-danger);
  background: var(--fm-danger-soft);
}
.risk-tag.p1 {
  color: var(--fm-warning);
  border-color: var(--fm-warning);
  background: var(--fm-warning-soft);
}
.report-time {
  font-size: 11px;
  color: var(--fm-muted);
  flex-shrink: 0;
}
.report-metrics {
  display: grid;
  grid-template-columns: repeat(8, minmax(0, 1fr));
  gap: 8px;
  margin-top: 14px;
}
.metric {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 8px 10px;
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
}
.m-label {
  font-size: 10px;
  color: var(--fm-muted);
}
.m-value {
  font-size: 14px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}
.m-value i {
  font-style: normal;
  font-size: 9px;
  font-weight: 500;
  color: var(--fm-muted);
  margin-left: 1px;
}
.m-value.good {
  color: var(--fm-success);
}
.m-value.warn {
  color: var(--fm-warning);
}
.report-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px dashed var(--fm-border);
}
.error-note {
  font-size: 11px;
  color: var(--fm-muted);
}
.error-note.bad {
  color: var(--fm-danger);
}
.report-actions {
  display: flex;
  align-items: center;
  gap: 4px;
}
.empty {
  padding: 40px 24px;
  text-align: center;
}
.empty-icon {
  width: 48px;
  height: 48px;
  margin: 0 auto 12px;
  border-radius: var(--fm-radius);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
}
.empty-title {
  font-size: 14px;
  font-weight: 600;
  margin-bottom: 6px;
}
.empty-desc {
  font-size: 12px;
  color: var(--fm-muted);
}
@media (max-width: 1180px) {
  .report-metrics {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}
.compare-table {
  border: 1px solid var(--fm-border);
  overflow: hidden;
}
.compare-row {
  display: grid;
  grid-auto-flow: column;
  grid-auto-columns: minmax(0, 1fr);
  grid-template-columns: 110px;
  border-bottom: 1px solid var(--fm-border);
}
.compare-row:last-of-type {
  border-bottom: none;
}
.compare-head {
  background: var(--fm-surface-alt);
}
.compare-label {
  padding: 9px 12px;
  font-size: 11.5px;
  color: var(--fm-muted);
  border-right: 1px solid var(--fm-border);
}
.compare-col {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 9px 12px;
  font-size: 12px;
  border-right: 1px solid var(--fm-border);
  overflow: hidden;
  text-overflow: ellipsis;
}
.compare-col:last-child {
  border-right: none;
}
.compare-head .compare-col b {
  font-size: 12.5px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.compare-head .compare-col i {
  font-style: normal;
  font-size: 10.5px;
  color: var(--fm-muted);
}
.compare-tip {
  padding: 8px 12px;
  font-size: 10.5px;
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
}
</style>
