<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRouter } from 'vue-router'

defineOptions({ name: 'Plans' })
import { message, Modal } from 'ant-design-vue'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import {
  CopyOutlined,
  DeleteOutlined,
  DesktopOutlined,
  ExportOutlined,
  EyeOutlined,
  ImportOutlined,
  LineChartOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons-vue'
import PageHeader from '@/components/PageHeader.vue'
import LineChart from '@/components/LineChart.vue'
import { useProjectStore } from '@/stores/project'
import { usePageState } from '@/composables/usePageState'
import * as api from '@/api'
import { ensurePoolPreview } from '@/utils/poolGate'
import type {
  PlanImportPreview,
  PlanSummary,
  PoolBinding,
  StressReport,
  StressStage,
  TestPlan,
} from '@/types/models'

const router = useRouter()
const projectStore = useProjectStore()

const loading = ref(false)
const plans = ref<PlanSummary[]>([])
const projects = ref<{ id: number; name: string }[]>([])
const reports = ref<StressReport[]>([])
const projectFilter = usePageState<number | null>('plans.project', null)
const keyword = usePageState('plans.keyword', '')
const includeSensitive = usePageState('plans.include-sensitive', false)
const selectedIds = ref<number[]>([])

const detailOpen = ref(false)
const detailLoading = ref(false)
const detail = ref<TestPlan | null>(null)

const trendOpen = ref(false)
const trendPlan = ref<{ id: number; name: string } | null>(null)
/** 趋势只取完成的报告，按时间正序，最多 20 次 */
const trendReports = computed(() => {
  const planId = trendPlan.value?.id
  if (!planId) return []
  return reports.value
    .filter((item) => item.planId === planId && item.status === 'completed')
    .sort((a, b) => a.createdAt - b.createdAt)
    .slice(-20)
})
const trendLabels = computed(() => trendReports.value.map((item) => `R-${item.id}`))
const trendQpsSeries = computed(() => [
  { name: '平均 QPS', color: 'var(--fm-primary)', values: trendReports.value.map((item) => item.avgQps) },
])
const trendP95Series = computed(() => [
  { name: 'P95', color: 'var(--fm-warning)', values: trendReports.value.map((item) => item.p95Rt) },
])

const importOpen = ref(false)
const importing = ref(false)
const importPayload = ref('')
const importPreview = ref<PlanImportPreview | null>(null)
const importProjectId = ref<number | null>(null)

const filteredPlans = computed(() => {
  const query = keyword.value.trim().toLowerCase()
  if (!query) return plans.value
  return plans.value.filter(
    (item) =>
      item.name.toLowerCase().includes(query) ||
      (item.requestName ?? '').toLowerCase().includes(query) ||
      (item.resolvedUrl ?? item.urlTemplate ?? '').toLowerCase().includes(query),
  )
})

const listPage = ref(1)
const listPageSize = 20
const pagedPlans = computed(() =>
  filteredPlans.value.slice((listPage.value - 1) * listPageSize, listPage.value * listPageSize),
)

const allVisibleSelected = computed(
  () =>
    filteredPlans.value.length > 0 &&
    filteredPlans.value.every((item) => selectedIds.value.includes(item.id)),
)

function toggleSelect(id: number, checked: boolean) {
  if (checked) {
    if (!selectedIds.value.includes(id)) selectedIds.value = [...selectedIds.value, id]
  } else {
    selectedIds.value = selectedIds.value.filter((item) => item !== id)
  }
}

function toggleSelectAll(checked: boolean) {
  const visible = filteredPlans.value.map((item) => item.id)
  if (checked) {
    selectedIds.value = [...new Set([...selectedIds.value, ...visible])]
  } else {
    selectedIds.value = selectedIds.value.filter((id) => !visible.includes(id))
  }
}

watch([keyword, projectFilter], () => {
  listPage.value = 1
})

function resetFilters() {
  keyword.value = ''
  projectFilter.value = null
  listPage.value = 1
  void loadAll()
}

const detailReports = computed(() => {
  if (!detail.value) return []
  return reports.value.filter((item) => item.planId === detail.value?.id).slice(0, 10)
})

function fmtTime(value?: number | null) {
  if (!value) return '—'
  const date = new Date(value)
  return date.toLocaleString('zh-CN', { hour12: false })
}

function fmtNum(value?: number | null, digits = 1) {
  if (value == null || !Number.isFinite(value)) return '—'
  return value >= 1000 ? value.toFixed(0) : value.toFixed(digits)
}

function statusLabel(status?: string | null) {
  switch (status) {
    case 'completed':
      return '完成'
    case 'stopped':
      return '已停止'
    case 'failed':
      return '失败'
    default:
      return status || '—'
  }
}

async function loadAll() {
  loading.value = true
  try {
    if (!projectStore.projects.length) await projectStore.loadProjects()
    projects.value = projectStore.projects.map((item) => ({ id: item.id, name: item.name }))
    const [planList, reportList] = await Promise.all([
      api.planList(projectFilter.value),
      api.reportList(200),
    ])
    plans.value = planList
    reports.value = reportList
    selectedIds.value = []
    listPage.value = 1
  } catch (e) {
    message.error(String(e))
  } finally {
    loading.value = false
  }
}

function switchTab(key: string | number) {
  if (key === 'stress') router.push('/stress')
  else if (key === 'reports') router.push('/reports')
}

/** 计划详情 / 列表运行前统一做池预览，失败或取消都不进入压测页 */
async function planPoolGate(planId: number): Promise<boolean> {
  const loaded = detail.value?.id === planId ? detail.value : await api.planGet(planId)
  const config = loaded.config as {
    settings?: { poolBindings?: PoolBinding[]; mode?: string; concurrent?: number }
    stages?: StressStage[]
  } | null
  const bindings = config?.settings?.poolBindings ?? []
  if (!bindings.length) return true
  const vuCount =
    config?.settings?.mode === 'stages'
      ? Math.max(0, ...(config?.stages ?? []).map((stage) => Number(stage.concurrent) || 0))
      : Number(config?.settings?.concurrent ?? 0)
  return ensurePoolPreview(bindings, vuCount, '运行计划前确认参数 / Token 池')
}

async function runPlan(plan: { id: number }) {
  try {
    if (!(await planPoolGate(plan.id))) return
  } catch (e) {
    message.error(String(e))
    return
  }
  router.push({ path: '/stress', query: { planId: String(plan.id) } })
}

async function runInWindow(plan: { id: number }) {
  try {
    if (!(await planPoolGate(plan.id))) return
    await api.stressOpenWindow(plan.id, null)
  } catch (e) {
    message.error(String(e))
  }
}

async function duplicatePlan(plan: PlanSummary) {
  try {
    await api.planDuplicate(plan.id)
    message.success(`已复制计划「${plan.name}」`)
    await loadAll()
  } catch (e) {
    message.error(String(e))
  }
}

function deletePlan(plan: PlanSummary) {
  Modal.confirm({
    title: `删除计划「${plan.name}」？`,
    content: '只删除保存的压测配置，已生成的报告不受影响；运行中的计划不能删除。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      try {
        await api.planDelete(plan.id)
        message.success('计划已删除')
        await loadAll()
      } catch (e) {
        message.error(String(e))
        throw e
      }
    },
  })
}

function openTrend(plan: { id: number; name: string }) {
  trendPlan.value = { id: plan.id, name: plan.name }
  trendOpen.value = true
}

async function openDetail(plan: PlanSummary) {
  detailOpen.value = true
  detailLoading.value = true
  detail.value = null
  try {
    detail.value = await api.planGet(plan.id)
  } catch (e) {
    message.error(String(e))
    detailOpen.value = false
  } finally {
    detailLoading.value = false
  }
}

async function exportPlans(ids: number[]) {
  if (!ids.length) {
    message.warning('请先选择要导出的计划')
    return
  }
  const doExport = async () => {
    try {
      const text = await api.planExport(ids, includeSensitive.value)
      const path = await saveDialog({
        defaultPath: `astroman-plans-${Date.now()}.json`,
        filters: [{ name: 'JSON', extensions: ['json'] }],
      })
      if (!path) return
      await api.fileWriteText(path, text)
      message.success(`已导出 ${ids.length} 个计划`)
    } catch (e) {
      message.error(String(e))
    }
  }
  if (includeSensitive.value) {
    Modal.confirm({
      title: '导出包含敏感信息？',
      content:
        '将写入认证信息、密钥变量与解析后的完整地址，可能包含 token / 签名，请确认文件存放位置安全。',
      okText: '确认导出',
      okType: 'danger',
      cancelText: '取消',
      onOk: doExport,
    })
    return
  }
  await doExport()
}

async function pickImport() {
  try {
    const path = await openDialog({
      multiple: false,
      filters: [{ name: '计划 JSON', extensions: ['json'] }],
    })
    if (!path || Array.isArray(path)) return
    const text = await api.fileReadText(path)
    importPayload.value = text
    importProjectId.value = projectFilter.value ?? projects.value[0]?.id ?? null
    if (!importProjectId.value) {
      message.warning('请先在顶部选择导入目标项目')
      return
    }
    importPreview.value = await api.planImportPreview(text, importProjectId.value)
    importOpen.value = true
  } catch (e) {
    message.error(String(e))
  }
}

async function refreshImportPreview() {
  if (!importPayload.value || !importProjectId.value) return
  try {
    importPreview.value = await api.planImportPreview(
      importPayload.value,
      importProjectId.value,
    )
  } catch (e) {
    message.error(String(e))
  }
}

async function applyImport() {
  if (!importPayload.value || !importProjectId.value || !importPreview.value?.formatOk) {
    message.warning('文件格式不正确，无法导入')
    return
  }
  importing.value = true
  try {
    const ids = await api.planImportApply(importPayload.value, importProjectId.value)
    message.success(`已导入 ${ids.length} 个计划`)
    importOpen.value = false
    await loadAll()
  } catch (e) {
    message.error(String(e))
  } finally {
    importing.value = false
  }
}

onMounted(loadAll)
</script>

<template>
  <div class="page">
    <PageHeader
      eyebrow="Stress Plans"
      title="压测计划"
      subtitle="跨项目统一管理压测配置：直接运行、新窗口运行、复制、导入导出"
    >
      <a-button @click="pickImport">
        <template #icon><ImportOutlined /></template>
        导入计划
      </a-button>
      <a-button type="primary" @click="router.push('/stress')">
        <template #icon><PlusOutlined /></template>
        新建计划
      </a-button>
    </PageHeader>

    <a-tabs :active-key="'plans'" size="small" class="stress-top-tabs" @change="switchTab">
      <a-tab-pane key="stress" tab="压测" />
      <a-tab-pane key="plans" tab="计划" />
      <a-tab-pane key="reports" tab="报告" />
    </a-tabs>

    <div class="fm-card plan-toolbar">
      <div class="toolbar-left">
        <a-select
          v-model:value="projectFilter"
          allow-clear
          placeholder="全部项目"
          class="project-select"
          :options="projects.map((item) => ({ value: item.id, label: item.name }))"
          @change="loadAll"
        />
        <a-input v-model:value="keyword" allow-clear placeholder="搜索计划名 / 接口 / 地址" class="search">
          <template #prefix><SearchOutlined /></template>
        </a-input>
      </div>
      <div class="toolbar-right">
        <a-checkbox v-model:checked="includeSensitive" class="sens-check">导出包含敏感信息</a-checkbox>
        <a-button :disabled="!selectedIds.length" @click="exportPlans(selectedIds)">
          <template #icon><ExportOutlined /></template>
          导出所选（{{ selectedIds.length }}）
        </a-button>
        <a-button :loading="loading" @click="loadAll">
          <template #icon><ReloadOutlined /></template>
          刷新
        </a-button>
      </div>
    </div>

    <a-spin :spinning="loading">
      <div v-if="filteredPlans.length" class="fm-card plans-card">
        <div class="plans-head">
          <a-checkbox
            :checked="allVisibleSelected"
            :indeterminate="selectedIds.length > 0 && !allVisibleSelected"
            @change="toggleSelectAll(Boolean(($event.target as HTMLInputElement)?.checked))"
          />
          <span class="head-col col-main">计划 / 目标接口</span>
          <span class="head-col col-mode">压测方式</span>
          <span class="head-col col-run">最近运行</span>
          <span class="head-col col-report">报告</span>
          <span class="head-col col-actions">操作</span>
        </div>
        <div class="plans-list">
          <article
            v-for="record in pagedPlans"
            :key="record.id"
            class="plan-row"
            :class="{ selected: selectedIds.includes(record.id) }"
          >
            <a-checkbox
              class="row-check"
              :checked="selectedIds.includes(record.id)"
              @change="toggleSelect(record.id, Boolean(($event.target as HTMLInputElement)?.checked))"
            />
            <div class="plan-main">
              <div class="plan-title-line">
                <button type="button" class="plan-name" :title="record.name" @click="openDetail(record)">
                  {{ record.name }}
                </button>
                <span
                  class="status-pill"
                  :class="record.lastStatus === 'completed' ? 'ok' : record.lastStatus === 'failed' ? 'bad' : 'muted'"
                >
                  {{ statusLabel(record.lastStatus) }}
                </span>
              </div>
              <div class="plan-sub">
                <span class="method-chip" :class="`method-${(record.method || 'GET').toLowerCase()}`">
                  {{ record.method || 'GET' }}
                </span>
                <span class="request-name" :title="record.requestName || ''">
                  {{ record.requestName || '未绑定接口' }}
                </span>
                <span v-if="record.requestMissing" class="missing-tag">接口已删除</span>
                <span class="meta-sep">·</span>
                <span class="meta-text">{{ record.projectName || '—' }}</span>
                <span class="meta-sep">·</span>
                <span class="meta-text">{{ record.envName || '未绑定环境' }}</span>
              </div>
              <div class="plan-url mono" :title="record.resolvedUrl || record.urlTemplate || ''">
                {{ record.resolvedUrl || record.urlTemplate || '—' }}
              </div>
            </div>
            <div class="plan-cell col-mode">
              <span class="cell-label">压测方式</span>
              <span class="mode-text">{{ record.stagesSummary || '—' }}</span>
            </div>
            <div class="plan-cell col-run">
              <span class="cell-label">最近运行</span>
              <span class="run-time">{{ fmtTime(record.lastRunAt) }}</span>
            </div>
            <div class="plan-cell col-report">
              <span class="cell-label">报告</span>
              <button
                v-if="record.reportCount"
                type="button"
                class="report-link"
                @click="router.push('/reports')"
              >
                {{ record.reportCount }} 份
              </button>
              <span v-else class="muted">0</span>
            </div>
            <div class="plan-actions">
              <a-button size="small" type="primary" ghost @click="runPlan(record)">
                <template #icon><PlayCircleOutlined /></template>
                运行
              </a-button>
              <a-tooltip title="在独立窗口运行，主窗口可继续做别的">
                <a-button size="small" @click="runInWindow(record)">
                  <template #icon><DesktopOutlined /></template>
                  新窗口
                </a-button>
              </a-tooltip>
              <a-dropdown>
                <a-button size="small" type="text" title="更多操作">更多</a-button>
                <template #overlay>
                  <a-menu>
                    <a-menu-item key="detail" @click="openDetail(record)">
                      <EyeOutlined /> 查看详情
                    </a-menu-item>
                    <a-menu-item key="duplicate" @click="duplicatePlan(record)">
                      <CopyOutlined /> 复制计划
                    </a-menu-item>
                    <a-menu-item key="export" @click="exportPlans([record.id])">
                      <ExportOutlined /> 导出 JSON
                    </a-menu-item>
                    <a-menu-divider />
                    <a-menu-item key="delete" danger @click="deletePlan(record)">
                      <DeleteOutlined /> 删除
                    </a-menu-item>
                  </a-menu>
                </template>
              </a-dropdown>
            </div>
          </article>
        </div>
        <div class="plans-foot">
          <span class="foot-info">共 {{ filteredPlans.length }} 个计划 · 已选 {{ selectedIds.length }}</span>
          <a-pagination
            v-if="filteredPlans.length > listPageSize"
            v-model:current="listPage"
            :page-size="listPageSize"
            :total="filteredPlans.length"
            :show-size-changer="false"
            size="small"
          />
        </div>
      </div>

      <div v-else-if="!loading" class="fm-card empty-plans-card">
        <div class="empty-icon"><ThunderboltOutlined /></div>
        <div class="empty-title">
          {{ keyword.trim() || projectFilter ? '没有匹配的压测计划' : '还没有压测计划' }}
        </div>
        <div class="empty-desc">
          {{
            keyword.trim() || projectFilter
              ? '调整搜索关键词或项目筛选后再试。'
              : '在压测页配置好并发、时长与 SLA 后保存为计划，即可在这里统一运行、对比与导出。'
          }}
        </div>
        <div class="empty-actions">
          <a-button v-if="keyword.trim() || projectFilter" @click="resetFilters">清空筛选</a-button>
          <a-button @click="pickImport"><ImportOutlined /> 导入计划</a-button>
          <a-button type="primary" @click="router.push('/stress')"><PlusOutlined /> 去创建计划</a-button>
        </div>
      </div>
    </a-spin>

    <!-- 计划详情 -->
    <a-modal v-model:open="detailOpen" title="计划详情" :width="820" :footer="null">
      <a-spin :spinning="detailLoading">
        <div v-if="detail" class="detail-body">
          <div class="detail-head">
            <div>
              <div class="detail-name">{{ detail.name }}</div>
              <div class="detail-sub">
                <span>项目 ID {{ detail.projectId }}</span>
                <span v-if="detail.requestId"> · 接口 ID {{ detail.requestId }}</span>
              </div>
            </div>
            <div class="detail-actions">
              <a-button @click="openTrend({ id: detail.id, name: detail.name })">
                <template #icon><LineChartOutlined /></template>
                趋势
              </a-button>
              <a-button @click="runPlan({ id: detail.id })">
                <template #icon><PlayCircleOutlined /></template>
                运行
              </a-button>
              <a-button type="primary" @click="runInWindow({ id: detail.id })">
                <template #icon><DesktopOutlined /></template>
                新窗口运行
              </a-button>
            </div>
          </div>

          <div class="detail-grid">
            <div class="detail-item">
              <span class="detail-label">压测方式</span>
              <span>{{ filteredPlans.find((item) => item.id === detail?.id)?.stagesSummary || '—' }}</span>
            </div>
            <div class="detail-item">
              <span class="detail-label">环境</span>
              <span>{{ filteredPlans.find((item) => item.id === detail?.id)?.envName || '—' }}</span>
            </div>
            <div class="detail-item span-2">
              <span class="detail-label">目标地址</span>
              <span class="mono break">
                {{ filteredPlans.find((item) => item.id === detail?.id)?.resolvedUrl
                  || filteredPlans.find((item) => item.id === detail?.id)?.urlTemplate || '—' }}
              </span>
            </div>
          </div>

          <div class="detail-section-title">最近报告</div>
          <div v-if="detailReports.length" class="detail-reports">
            <div v-for="report in detailReports" :key="report.id" class="detail-report">
              <a-button type="link" size="small" @click="router.push(`/reports/${report.id}`)">
                R-{{ report.id }} · {{ statusLabel(report.status) }}
              </a-button>
              <span class="mono">{{ fmtTime(report.createdAt) }}</span>
              <span>P95 {{ fmtNum(report.p95Rt) }} ms</span>
              <span>{{ fmtNum(report.avgQps) }} QPS</span>
              <span>错误率 {{ fmtNum(report.errorRate) }}%</span>
            </div>
          </div>
          <div v-else class="detail-empty">该计划还没有生成报告</div>

          <div class="detail-section-title">配置快照</div>
          <pre class="config-json">{{ JSON.stringify(detail.config, null, 2) }}</pre>
        </div>
      </a-spin>
    </a-modal>

    <!-- 计划趋势 -->
    <a-modal
      v-model:open="trendOpen"
      :title="`计划趋势 · ${trendPlan?.name ?? ''}`"
      :width="880"
      :footer="null"
    >
      <div v-if="trendReports.length" class="trend-body">
        <div class="trend-chart">
          <div class="trend-head">
            <span class="trend-title">平均 QPS</span>
            <span class="trend-sub">最近 {{ trendReports.length }} 次完成的报告</span>
          </div>
          <LineChart :series="trendQpsSeries" :labels="trendLabels" unit="QPS" :height="180" :area="false" />
        </div>
        <div class="trend-chart">
          <div class="trend-head">
            <span class="trend-title">P95 响应时间</span>
            <span class="trend-sub">观察延迟随版本迭代的变化</span>
          </div>
          <LineChart :series="trendP95Series" :labels="trendLabels" unit="ms" :height="180" :area="false" />
        </div>
      </div>
      <div v-else class="detail-empty">该计划还没有已完成、可对比的报告</div>
    </a-modal>

    <!-- 导入预览 -->
    <a-modal
      v-model:open="importOpen"
      title="导入压测计划"
      :width="760"
      ok-text="确认导入"
      cancel-text="取消"
      :ok-button-props="{ disabled: !importPreview?.formatOk }"
      :confirm-loading="importing"
      @ok="applyImport"
    >
      <div class="import-body">
        <div class="import-row">
          <span class="import-label">目标项目</span>
          <a-select
            v-model:value="importProjectId"
            style="width: 240px"
            :options="projects.map((item) => ({ value: item.id, label: item.name }))"
            @change="refreshImportPreview"
          />
          <span v-if="importPreview?.includesSensitive" class="import-warn">
            文件包含敏感信息，导入后请检查变量值
          </span>
        </div>

        <div v-if="importPreview && !importPreview.formatOk" class="import-invalid">
          文件格式不正确，需要 astroman.stress-plan/v1 格式
        </div>

        <div v-else-if="importPreview" class="import-list">
          <div v-for="(item, index) in importPreview.plans" :key="index" class="import-item">
            <div class="import-item-head">
              <span class="import-item-name">{{ item.planName }}</span>
              <span class="method-chip">{{ item.requestMethod || 'GET' }}</span>
              <span class="url-cell mono" :title="item.requestUrl">{{ item.requestUrl }}</span>
            </div>
            <div class="import-item-meta">
              <span>环境：{{ item.envName || '未绑定' }}</span>
              <span v-if="item.missingVars.length" class="import-warn">
                缺少变量：{{ item.missingVars.join('、') }}
              </span>
              <span v-if="item.hasSensitive" class="import-warn">包含敏感字段</span>
              <span v-for="warning in item.warnings" :key="warning" class="import-warn">{{ warning }}</span>
            </div>
          </div>
        </div>
      </div>
    </a-modal>
  </div>
</template>

<style scoped>
.stress-top-tabs {
  margin: -8px 0 14px;
}

.stress-top-tabs :deep(.ant-tabs-nav) {
  margin: 0;
}

.plan-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  padding: 10px 12px;
  margin-bottom: 12px;
  background: linear-gradient(135deg, var(--fm-surface), var(--fm-surface-alt));
}

.toolbar-left {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  min-width: 0;
}

.project-select {
  width: 188px;
}

.plan-toolbar .search {
  width: 280px;
  max-width: 52vw;
}

.toolbar-right {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.sens-check {
  font-size: 11.5px;
  white-space: nowrap;
}

.plans-card {
  overflow: hidden;
  overflow-x: auto;
}

.plans-head,
.plan-row {
  display: grid;
  grid-template-columns: 20px minmax(250px, 1.7fr) minmax(130px, 0.9fr) minmax(120px, 0.8fr) 60px 236px;
  gap: 12px;
  align-items: center;
  min-width: 960px;
}

.plans-head {
  padding: 8px 14px;
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
  font-size: 10px;
  color: var(--fm-muted);
}

.head-col {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.col-report,
.head-col.col-report {
  text-align: center;
}

.head-col.col-actions {
  text-align: right;
}

.plans-list {
  min-width: 960px;
}

.plan-row {
  padding: 11px 14px;
  border-bottom: 1px solid var(--fm-border);
  transition: background var(--fm-dur-fast) var(--fm-ease);
}

.plan-row:last-child {
  border-bottom: 0;
}

.plan-row:hover {
  background: color-mix(in srgb, var(--fm-surface-alt) 65%, transparent);
}

.plan-row.selected {
  background: color-mix(in srgb, var(--fm-primary-soft) 60%, var(--fm-surface));
}

.plan-main {
  min-width: 0;
}

.plan-title-line {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.plan-name {
  padding: 0;
  border: 0;
  background: transparent;
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text);
  text-align: left;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
}

.plan-name:hover {
  color: var(--fm-primary);
}

.plan-sub {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px 6px;
  margin-top: 5px;
  font-size: 11px;
  color: var(--fm-muted);
}

.request-name {
  color: var(--fm-text-2);
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 100%;
}

.missing-tag {
  flex: none;
  padding: 0 5px;
  border: 1px solid var(--fm-warning);
  border-radius: var(--fm-radius-sm);
  color: var(--fm-warning);
  font-size: 9.5px;
  line-height: 15px;
}

.meta-sep {
  color: var(--fm-border-strong);
}

.meta-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 160px;
}

.plan-url {
  margin-top: 4px;
  font-size: 10.5px;
  color: var(--fm-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.method-chip {
  display: inline-block;
  flex: none;
  padding: 0 6px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-method-other-soft);
  color: var(--fm-method-other);
  font-size: 9.5px;
  font-weight: 600;
  font-family: var(--fm-font-mono);
  line-height: 17px;
}

.method-chip.method-get {
  background: var(--fm-method-get-soft);
  color: var(--fm-method-get);
}

.method-chip.method-post {
  background: var(--fm-method-post-soft);
  color: var(--fm-method-post);
}

.method-chip.method-put {
  background: var(--fm-method-put-soft);
  color: var(--fm-method-put);
}

.method-chip.method-patch {
  background: var(--fm-method-patch-soft);
  color: var(--fm-method-patch);
}

.method-chip.method-delete {
  background: var(--fm-method-delete-soft);
  color: var(--fm-method-delete);
}

.plan-cell {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.cell-label {
  display: none;
  font-size: 9.5px;
  color: var(--fm-muted);
}

.mode-text {
  font-size: 11.5px;
  color: var(--fm-text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.run-time {
  font-size: 11px;
  color: var(--fm-text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.report-link {
  padding: 0;
  border: 0;
  background: transparent;
  font-family: inherit;
  font-size: 11.5px;
  color: var(--fm-primary);
  cursor: pointer;
}

.report-link:hover {
  text-decoration: underline;
}

.status-pill {
  display: inline-flex;
  align-items: center;
  flex: none;
  padding: 1px 8px;
  border: 1px solid transparent;
  border-radius: var(--fm-radius-pill);
  font-size: 10px;
  line-height: 16px;
  white-space: nowrap;
}

.status-pill.ok {
  color: var(--fm-success);
  background: var(--fm-success-soft);
}

.status-pill.bad {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.status-pill.muted {
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
  border-color: var(--fm-border);
}

.plan-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 5px;
}

.plan-actions :deep(.ant-btn) {
  height: 26px;
  padding: 0 8px;
  font-size: 11px;
}

.plans-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  min-width: 960px;
  padding: 10px 14px;
  border-top: 1px solid var(--fm-border);
  background: var(--fm-surface-alt);
  font-size: 10.5px;
  color: var(--fm-muted);
}

.url-cell {
  display: block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--fm-text-2);
}

.empty-plans-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 56px 24px;
  text-align: center;
}

.empty-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 54px;
  height: 54px;
  margin-bottom: 14px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 24px;
}

.empty-title {
  margin-bottom: 6px;
  font-size: 15px;
  font-weight: 600;
  color: var(--fm-text);
}

.empty-desc {
  max-width: 440px;
  margin-bottom: 16px;
  font-size: 12px;
  line-height: 1.7;
  color: var(--fm-muted);
}

.empty-actions {
  display: flex;
  justify-content: center;
  flex-wrap: wrap;
  gap: 8px;
}

.detail-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.detail-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
}

.detail-name {
  font-size: 16px;
  font-weight: 600;
}

.detail-sub {
  margin-top: 4px;
  font-size: 11px;
  color: var(--fm-muted);
}

.detail-actions {
  display: flex;
  gap: 8px;
}

.detail-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--fm-border);
  border-radius: 4px;
  background: var(--fm-surface-alt);
}

.detail-item {
  display: flex;
  flex-direction: column;
  gap: 3px;
  font-size: 12px;
}

.detail-item.span-2 {
  grid-column: span 2;
}

.detail-label {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.detail-section-title {
  font-size: 12px;
  font-weight: 600;
  padding-top: 4px;
}

.detail-reports {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--fm-border);
  border-radius: 4px;
}

.detail-report {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 6px 10px;
  font-size: 11.5px;
  border-bottom: 1px solid var(--fm-border);
}

.detail-report:last-child {
  border-bottom: none;
}

.detail-empty {
  padding: 14px;
  text-align: center;
  font-size: 11.5px;
  color: var(--fm-muted);
  border: 1px dashed var(--fm-border);
  border-radius: 4px;
}

.trend-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.trend-chart {
  padding: 10px 12px;
  border: 1px solid var(--fm-border);
  border-radius: 4px;
  background: var(--fm-surface-alt);
}

.trend-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-bottom: 6px;
}

.trend-title {
  font-size: 12px;
  font-weight: 600;
}

.trend-sub {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.config-json {
  margin: 0;
  max-height: 240px;
  overflow: auto;
  padding: 10px 12px;
  border: 1px solid var(--fm-border);
  border-radius: 4px;
  background: var(--fm-surface-alt);
  font-family: var(--fm-font-mono);
  font-size: 11px;
  line-height: 1.55;
}

.import-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.import-row {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.import-label {
  font-size: 12px;
  color: var(--fm-text-2);
}

.import-warn {
  color: var(--fm-warning);
  font-size: 11px;
}

.import-invalid {
  padding: 16px;
  border: 1px dashed var(--fm-danger);
  border-radius: 4px;
  color: var(--fm-danger);
  text-align: center;
}

.import-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 380px;
  overflow: auto;
}

.import-item {
  padding: 8px 10px;
  border: 1px solid var(--fm-border);
  border-radius: 4px;
}

.import-item-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.import-item-name {
  font-weight: 600;
  font-size: 12.5px;
  flex: none;
}

.import-item-head .url-cell {
  flex: 1;
  min-width: 0;
}

.import-item-meta {
  display: flex;
  gap: 12px;
  flex-wrap: wrap;
  margin-top: 5px;
  font-size: 11px;
  color: var(--fm-muted);
}

.break {
  word-break: break-all;
  white-space: normal;
}
</style>
