<script setup lang="ts">
import { computed } from 'vue'
import { WarningOutlined } from '@ant-design/icons-vue'
import {
  FLOW_KIND_LABEL,
  FLOW_STATUS_LABEL,
  type AutomationFlowModel,
  type FlowCaseKind,
  type FlowCaseNode,
  type FlowNodeStatus,
  type FlowStageNode,
} from '@/utils/automationFlow'

const props = withDefaults(
  defineProps<{
    model: AutomationFlowModel
    /** 运行抽屉等紧凑场景：隐藏底部图例并收紧间距 */
    compact?: boolean
  }>(),
  { compact: false },
)

const emit = defineEmits<{
  (e: 'select-case', caseId: number): void
}>()

const kindCounts = computed(() =>
  (Object.entries(props.model.counts.byKind) as [FlowCaseKind, number][])
    .filter(([, count]) => count > 0)
    .map(([kind, count]) => ({ kind, count, label: FLOW_KIND_LABEL[kind] })),
)

const legendStatuses: FlowNodeStatus[] = [
  'idle',
  'pending',
  'passed',
  'failed',
  'error',
  'skipped',
  'disabled',
]

function statusLabel(status: FlowNodeStatus) {
  return FLOW_STATUS_LABEL[status] ?? status
}

function statusClass(status: FlowNodeStatus) {
  return `status-${status}`
}

function stageBadge(stage: FlowStageNode) {
  if (!stage.configured) return '未配置'
  if (props.model.hasRun) return statusLabel(stage.status)
  return '已配置'
}

function stageBadgeClass(stage: FlowStageNode) {
  if (!stage.configured) return 'status-disabled'
  if (props.model.hasRun) return statusClass(stage.status)
  return 'status-idle'
}

function nodeTitle(node: FlowCaseNode) {
  const parts = [
    `${node.order}. ${node.name}（${node.kindLabel}）`,
    `状态：${statusLabel(node.status)}`,
  ]
  if (node.tags.length) parts.push(`标签：${node.tags.join(', ')}`)
  if (node.dependencyNames.length) parts.push(`依赖：${node.dependencyNames.join('、')}`)
  if (node.datasetName) parts.push(`数据集：${node.datasetName}（${node.datasetRows} 行）`)
  if (node.attempts > 1) parts.push(`尝试次数：${node.attempts}`)
  if (node.durationMs) parts.push(`耗时：${node.durationMs} ms`)
  if (node.warnings.length) parts.push(...node.warnings)
  return parts.join('\n')
}
</script>

<template>
  <div class="af" :class="{ 'is-compact': compact }">
    <div v-if="model.warnings.length" class="af-warnings">
      <div v-for="(item, index) in model.warnings" :key="index" class="af-warning">
        <WarningOutlined />
        <span>{{ item }}</span>
      </div>
    </div>

    <div class="af-canvas">
      <div class="af-stage" :class="{ muted: !model.prepare.configured }">
        <div class="stage-kicker">01 · 准备</div>
        <div class="stage-title">{{ model.prepare.title }}</div>
        <div class="stage-sub">{{ model.prepare.subtitle }}</div>
        <div v-if="model.prepare.chips.length" class="stage-chips">
          <span v-for="chip in model.prepare.chips" :key="chip" class="mini-chip">{{ chip }}</span>
        </div>
      </div>

      <span class="af-arrow" aria-hidden="true">
        <svg viewBox="0 0 28 12" width="26" height="12" fill="none">
          <path d="M1 6h24M19 1l6 5-6 5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </span>

      <div class="af-stage" :class="{ muted: !model.setup.configured }">
        <div class="stage-head">
          <span class="stage-kicker">02 · 初始化</span>
          <span class="stage-pill" :class="stageBadgeClass(model.setup)">{{ stageBadge(model.setup) }}</span>
        </div>
        <div class="stage-title">{{ model.setup.title }}</div>
        <div class="stage-sub">{{ model.setup.subtitle }}</div>
        <div v-if="model.setup.chips.length" class="stage-chips">
          <span v-for="chip in model.setup.chips" :key="chip" class="mini-chip">{{ chip }}</span>
        </div>
      </div>

      <span class="af-arrow" aria-hidden="true">
        <svg viewBox="0 0 28 12" width="26" height="12" fill="none">
          <path d="M1 6h24M19 1l6 5-6 5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </span>

      <div class="af-cases" :class="{ empty: !model.cases.length }">
        <div class="stage-head">
          <span class="stage-kicker">03 · 用例执行</span>
          <span class="cases-meta">
            {{ model.counts.enabled }} 启用<template v-if="model.counts.disabled"> · {{ model.counts.disabled }} 禁用</template>
          </span>
        </div>
        <div v-if="kindCounts.length" class="kind-counts">
          <span v-for="item in kindCounts" :key="item.kind" class="mini-chip" :class="`kind-${item.kind}`">
            {{ item.label }} {{ item.count }}
          </span>
        </div>
        <div class="cases-chain">
          <template v-for="(node, index) in model.cases" :key="node.caseId">
            <button
              type="button"
              class="flow-case-node"
              :class="[statusClass(node.status), { disabled: !node.enabled }]"
              :title="nodeTitle(node)"
              @click="emit('select-case', node.caseId)"
            >
              <span class="node-order">{{ node.order }}</span>
              <span class="node-kind" :class="`kind-${node.kind}`">{{ node.kindLabel }}</span>
              <span class="node-main">
                <span class="node-name">{{ node.name }}</span>
                <span v-if="node.badges.length" class="node-badges">
                  <span v-for="badge in node.badges" :key="badge" class="node-badge">{{ badge }}</span>
                </span>
              </span>
              <span class="node-status">{{ statusLabel(node.status) }}</span>
            </button>
            <span v-if="index < model.cases.length - 1" class="case-connector" aria-hidden="true"></span>
          </template>
          <div v-if="!model.cases.length" class="cases-empty">还没有用例，新增后会自动出现在流程中</div>
        </div>
      </div>

      <span class="af-arrow" aria-hidden="true">
        <svg viewBox="0 0 28 12" width="26" height="12" fill="none">
          <path d="M1 6h24M19 1l6 5-6 5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </span>

      <div class="af-stage" :class="{ muted: !model.teardown.configured }">
        <div class="stage-head">
          <span class="stage-kicker">04 · 收尾</span>
          <span class="stage-pill" :class="stageBadgeClass(model.teardown)">{{ stageBadge(model.teardown) }}</span>
        </div>
        <div class="stage-title">{{ model.teardown.title }}</div>
        <div class="stage-sub">{{ model.teardown.subtitle }}</div>
        <div v-if="model.teardown.chips.length" class="stage-chips">
          <span v-for="chip in model.teardown.chips" :key="chip" class="mini-chip">{{ chip }}</span>
        </div>
      </div>

      <span class="af-arrow" aria-hidden="true">
        <svg viewBox="0 0 28 12" width="26" height="12" fill="none">
          <path d="M1 6h24M19 1l6 5-6 5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </span>

      <div class="af-stage finish" :class="statusClass(model.finish.status)">
        <div class="stage-head">
          <span class="stage-kicker">05 · 产出</span>
          <span class="stage-pill" :class="statusClass(model.finish.status)">{{ statusLabel(model.finish.status) }}</span>
        </div>
        <div class="stage-title">{{ model.finish.title }}</div>
        <div class="stage-sub">{{ model.finish.subtitle }}</div>
        <div v-if="model.finish.chips.length" class="stage-chips">
          <span v-for="chip in model.finish.chips" :key="chip" class="mini-chip">{{ chip }}</span>
        </div>
      </div>
    </div>

    <div v-if="!compact" class="af-legend">
      <span v-for="status in legendStatuses" :key="status" class="legend-item">
        <i class="legend-dot" :class="statusClass(status)"></i>
        {{ statusLabel(status) }}
      </span>
      <span class="legend-hint">点击用例节点可编辑用例；悬停查看依赖、数据集与重试配置</span>
    </div>
  </div>
</template>

<style scoped>
.af {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}

.af-warnings {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 10px;
  border: 1px solid var(--fm-warning);
  background: var(--fm-warning-soft);
  border-radius: var(--fm-radius);
}

.af-warning {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--fm-warning);
}

.af-warning :deep(svg) {
  margin-top: 2px;
  flex-shrink: 0;
}

.af-canvas {
  display: flex;
  align-items: stretch;
  gap: 6px;
  overflow-x: auto;
  padding: 2px 2px 6px;
}

.af-stage,
.af-cases {
  flex: 0 0 auto;
  min-width: 152px;
  max-width: 208px;
  padding: 10px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.af-cases {
  min-width: 260px;
  max-width: 340px;
  flex: 1 1 300px;
  border-style: solid;
  background: var(--fm-surface-alt);
}

.af-stage.muted {
  border-style: dashed;
  opacity: 0.72;
}

.af-stage.status-passed {
  border-color: var(--fm-success);
}

.af-stage.status-failed,
.af-stage.status-error {
  border-color: var(--fm-danger);
}

.af-stage.status-pending {
  border-color: var(--fm-warning);
}

.stage-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.stage-kicker {
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.06em;
  color: var(--fm-muted);
  text-transform: uppercase;
}

.stage-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
  line-height: 1.5;
  word-break: break-word;
}

.stage-sub {
  font-size: 11px;
  line-height: 1.55;
  color: var(--fm-text-2);
  word-break: break-word;
}

.stage-chips,
.kind-counts {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-top: 2px;
}

.mini-chip {
  font-size: 10px;
  line-height: 16px;
  padding: 0 5px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
  color: var(--fm-muted);
  white-space: nowrap;
}

.af-cases .mini-chip {
  background: var(--fm-surface);
}

.mini-chip.kind-request { color: var(--fm-primary); }
.mini-chip.kind-python { color: var(--fm-warning); }
.mini-chip.kind-stress { color: var(--fm-danger); }

.af-arrow {
  flex: 0 0 auto;
  align-self: center;
  display: inline-flex;
  align-items: center;
  color: var(--fm-muted);
  opacity: 0.8;
}

.cases-meta {
  font-size: 10.5px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.cases-chain {
  display: flex;
  flex-direction: column;
  gap: 0;
  margin-top: 4px;
}

.flow-case-node {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  padding: 6px 7px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface);
  color: var(--fm-text);
  text-align: left;
  cursor: pointer;
  transition: border-color 0.14s, background 0.14s;
}

.flow-case-node:hover {
  border-color: var(--fm-primary);
}

.flow-case-node.disabled {
  border-style: dashed;
  opacity: 0.66;
}

.flow-case-node.status-passed {
  border-color: var(--fm-success);
  background: var(--fm-success-soft);
}

.flow-case-node.status-failed,
.flow-case-node.status-error {
  border-color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.flow-case-node.status-pending {
  border-color: var(--fm-warning);
  background: var(--fm-warning-soft);
}

.flow-case-node.status-skipped {
  border-style: dashed;
  background: var(--fm-surface-alt);
}

.node-order {
  width: 18px;
  flex-shrink: 0;
  text-align: center;
  font-family: var(--fm-font-mono);
  font-size: 10.5px;
  color: var(--fm-muted);
}

.node-kind {
  flex-shrink: 0;
  font-size: 9.5px;
  font-weight: 600;
  line-height: 15px;
  padding: 0 4px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
}

.node-kind.kind-request { color: var(--fm-primary); }
.node-kind.kind-python { color: var(--fm-warning); }
.node-kind.kind-stress { color: var(--fm-danger); }

.node-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.node-name {
  font-size: 12px;
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.node-badges {
  display: flex;
  flex-wrap: wrap;
  gap: 3px;
}

.node-badge {
  font-size: 9.5px;
  line-height: 14px;
  padding: 0 4px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
  white-space: nowrap;
}

.node-status {
  flex-shrink: 0;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-muted);
}

.status-passed .node-status,
.stage-pill.status-passed { color: var(--fm-success); }
.status-failed .node-status,
.status-error .node-status,
.stage-pill.status-failed,
.stage-pill.status-error { color: var(--fm-danger); }
.status-pending .node-status,
.stage-pill.status-pending { color: var(--fm-warning); }
.status-skipped .node-status,
.stage-pill.status-skipped { color: var(--fm-muted); }

.stage-pill {
  flex-shrink: 0;
  font-size: 10px;
  font-weight: 600;
  padding: 0 5px;
  line-height: 16px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
  white-space: nowrap;
}

.case-connector {
  width: 1px;
  height: 8px;
  margin-left: 16px;
  background: var(--fm-border);
}

.cases-empty {
  font-size: 11.5px;
  color: var(--fm-muted);
  padding: 10px 4px;
  text-align: center;
}

.af-legend {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  padding-top: 2px;
  font-size: 11px;
  color: var(--fm-muted);
}

.legend-item {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.legend-dot {
  width: 8px;
  height: 8px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-border);
  border: 1px solid var(--fm-muted);
}

.legend-dot.status-passed { background: var(--fm-success); border-color: var(--fm-success); }
.legend-dot.status-failed,
.legend-dot.status-error { background: var(--fm-danger); border-color: var(--fm-danger); }
.legend-dot.status-pending { background: var(--fm-warning); border-color: var(--fm-warning); }
.legend-dot.status-skipped,
.legend-dot.status-disabled { background: var(--fm-surface-alt); }

.legend-hint {
  margin-left: auto;
}

/* 紧凑模式（运行抽屉） */
.is-compact .af-canvas {
  gap: 4px;
  padding-bottom: 2px;
}

.is-compact .af-stage,
.is-compact .af-cases {
  min-width: 132px;
  max-width: 180px;
  padding: 8px;
}

.is-compact .af-cases {
  min-width: 230px;
  max-width: 320px;
  flex: 1 1 260px;
}

.is-compact .stage-sub {
  font-size: 10.5px;
}

.is-compact .flow-case-node {
  padding: 5px 6px;
}

@media (max-width: 1120px) {
  .af-canvas {
    flex-wrap: wrap;
  }

  .af-arrow {
    display: none;
  }

  .af-cases {
    flex-basis: 100%;
    max-width: none;
  }
}
</style>
