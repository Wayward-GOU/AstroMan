<script setup lang="ts">
import { computed } from 'vue'
import { message } from 'ant-design-vue'
import {
  CheckCircleFilled,
  CloseCircleFilled,
  CodeOutlined,
  CopyOutlined,
  WarningOutlined,
} from '@ant-design/icons-vue'
import type { ScriptAssertion, ScriptLog } from '@/utils/scriptRunner'
import { SCRIPT_PHASE_SHORT, summarizeScriptOutput } from '@/utils/scriptOutput'
import { copyToClipboard } from '@/utils/clipboard'

const props = withDefaults(
  defineProps<{
    logs?: ScriptLog[]
    assertions?: ScriptAssertion[]
    error?: string
    vars?: Record<string, string>
    durationMs?: number
    emptyText?: string
    compact?: boolean
  }>(),
  {
    logs: () => [],
    assertions: () => [],
    error: '',
    vars: () => ({}),
    durationMs: 0,
    emptyText: '',
    compact: false,
  },
)

const emit = defineEmits<{ (e: 'clear-vars'): void }>()

const summary = computed(() =>
  summarizeScriptOutput({
    logs: props.logs,
    assertions: props.assertions,
    error: props.error,
    durationMs: props.durationMs,
  }),
)

const varsList = computed(() => Object.entries(props.vars ?? {}).map(([key, value]) => ({ key, value })))

const hasAnything = computed(
  () => summary.value.hasOutput || summary.value.durationMs > 0 || varsList.value.length > 0,
)

const logText = computed(() =>
  props.logs
    .map((log) => `[${SCRIPT_PHASE_SHORT[log.phase] ?? log.phase}]${log.level === 'log' ? '' : `[${log.level}]`} ${log.text}`)
    .join('\n'),
)

function phaseLabel(phase: string) {
  return SCRIPT_PHASE_SHORT[phase as keyof typeof SCRIPT_PHASE_SHORT] ?? phase
}

function levelMark(level: string) {
  if (level === 'error') return '✕'
  if (level === 'warn') return '!'
  return '›'
}

async function copyLogs() {
  if (!logText.value) return
  try {
    await copyToClipboard(logText.value)
    message.success('脚本日志已复制')
  } catch (error) {
    message.error(String(error))
  }
}
</script>

<template>
  <div class="script-output" :class="{ compact }">
    <div v-if="hasAnything" class="so-summary">
      <span v-if="summary.logCount" class="so-chip">日志 {{ summary.logCount }}</span>
      <span v-if="summary.warnCount" class="so-chip warn">警告 {{ summary.warnCount }}</span>
      <span v-if="summary.errorLogCount" class="so-chip bad">错误 {{ summary.errorLogCount }}</span>
      <span
        v-if="summary.assertionTotal"
        class="so-chip"
        :class="summary.assertionFailed ? 'bad' : 'ok'"
      >
        断言 {{ summary.assertionPassed }}/{{ summary.assertionTotal }} 通过
      </span>
      <span v-if="summary.durationMs" class="so-chip muted">脚本耗时 {{ summary.durationMs }} ms</span>
      <span class="so-spacer" />
      <a-button v-if="logs.length" type="text" size="small" class="so-copy" @click="copyLogs">
        <template #icon><CopyOutlined /></template>
        复制日志
      </a-button>
    </div>

    <div v-if="error" class="so-error">
      <div class="so-error-head">
        <WarningOutlined />
        <span>脚本执行出错</span>
      </div>
      <pre class="so-error-text mono">{{ error }}</pre>
    </div>

    <section v-if="assertions.length" class="so-section">
      <div class="so-section-head">
        <span>断言结果</span>
        <span class="so-section-meta">
          通过 {{ summary.assertionPassed }} / 失败 {{ summary.assertionFailed }}
        </span>
      </div>
      <div class="so-assertions">
        <div
          v-for="(item, index) in assertions"
          :key="`${index}-${item.name}`"
          class="so-assertion"
          :class="{ failed: !item.passed }"
        >
          <CheckCircleFilled v-if="item.passed" class="so-assertion-icon ok" />
          <CloseCircleFilled v-else class="so-assertion-icon bad" />
          <div class="so-assertion-main">
            <div class="so-assertion-name">{{ item.name }}</div>
            <pre v-if="item.message" class="so-assertion-msg mono">{{ item.message }}</pre>
          </div>
          <span class="so-assertion-state">{{ item.passed ? '通过' : '失败' }}</span>
        </div>
      </div>
    </section>

    <section v-if="logs.length" class="so-section">
      <div class="so-section-head">
        <span>控制台输出</span>
        <span class="so-section-meta">{{ logs.length }} 条</span>
      </div>
      <div class="so-console">
        <div
          v-for="(log, index) in logs"
          :key="`log-${index}`"
          class="so-log"
          :class="log.level"
        >
          <span class="so-log-phase" :class="`p-${log.phase}`">{{ phaseLabel(log.phase) }}</span>
          <span class="so-log-mark" :class="log.level">{{ levelMark(log.level) }}</span>
          <span class="so-log-text mono">{{ log.text }}</span>
        </div>
      </div>
    </section>

    <section v-if="varsList.length" class="so-section">
      <div class="so-section-head">
        <span>运行时变量</span>
        <span class="so-section-meta">
          {{ varsList.length }} 个
          <a class="so-clear" @click="emit('clear-vars')">清空</a>
        </span>
      </div>
      <div class="so-vars">
        <div v-for="item in varsList" :key="item.key" class="so-var-row">
          <span class="so-var-key mono">{{ item.key }}</span>
          <span class="so-var-value mono">{{ item.value }}</span>
        </div>
      </div>
    </section>

    <div v-if="!hasAnything" class="so-empty">
      <CodeOutlined class="so-empty-icon" />
      <div class="so-empty-text">
        {{ emptyText || '脚本没有产生输出。在脚本中使用 console.log() 或 test() 即可在这里查看结果。' }}
      </div>
    </div>
  </div>
</template>

<style scoped>
.script-output {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-height: 0;
}

.script-output.compact {
  gap: 10px;
}

.so-summary {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.so-spacer {
  flex: 1;
}

.so-chip {
  display: inline-flex;
  align-items: center;
  height: 20px;
  padding: 0 8px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
  color: var(--fm-text-2);
  font-size: 10.5px;
  white-space: nowrap;
}

.so-chip.ok {
  color: var(--fm-success);
  background: var(--fm-success-soft);
  border-color: transparent;
}

.so-chip.warn {
  color: var(--fm-warning);
  background: var(--fm-warning-soft);
  border-color: transparent;
}

.so-chip.bad {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
  border-color: transparent;
}

.so-chip.muted {
  color: var(--fm-muted);
}

.so-copy {
  font-size: 11px;
  color: var(--fm-muted);
}

.so-error {
  border: 1px solid color-mix(in srgb, var(--fm-danger) 28%, transparent);
  border-left: 2px solid var(--fm-danger);
  border-radius: var(--fm-radius);
  background: var(--fm-danger-soft);
  padding: 10px 12px;
}

.so-error-head {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--fm-danger);
  font-size: 12px;
  font-weight: 600;
}

.so-error-text {
  margin: 6px 0 0;
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 11px;
  line-height: 1.65;
  color: var(--fm-text);
  max-height: 220px;
  overflow: auto;
}

.so-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.so-section-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.so-section-meta {
  font-size: 10.5px;
  font-weight: 400;
  color: var(--fm-muted);
}

.so-clear {
  margin-left: 6px;
  color: var(--fm-primary);
}

.so-assertions {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.so-assertion {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 7px 10px;
  border-radius: var(--fm-radius);
  border: 1px solid transparent;
  background: var(--fm-success-soft);
}

.so-assertion.failed {
  background: var(--fm-danger-soft);
}

.so-assertion-icon {
  margin-top: 2px;
  font-size: 12px;
  flex-shrink: 0;
}

.so-assertion-icon.ok {
  color: var(--fm-success);
}

.so-assertion-icon.bad {
  color: var(--fm-danger);
}

.so-assertion-main {
  flex: 1;
  min-width: 0;
}

.so-assertion-name {
  font-size: 12px;
  color: var(--fm-text);
  line-height: 1.5;
}

.so-assertion-msg {
  margin: 4px 0 0;
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 10.5px;
  line-height: 1.6;
  color: var(--fm-danger);
}

.so-assertion-state {
  flex-shrink: 0;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-success);
}

.so-assertion.failed .so-assertion-state {
  color: var(--fm-danger);
}

.so-console {
  display: flex;
  flex-direction: column;
  gap: 1px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-code-bg);
  padding: 6px 0;
  max-height: 320px;
  overflow: auto;
}

.so-log {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  padding: 4px 10px;
  line-height: 1.6;
}

.so-log.warn {
  background: color-mix(in srgb, var(--fm-warning) 9%, transparent);
}

.so-log.error {
  background: color-mix(in srgb, var(--fm-danger) 10%, transparent);
}

.so-log-phase {
  flex-shrink: 0;
  height: 16px;
  line-height: 16px;
  padding: 0 5px;
  border-radius: var(--fm-radius-sm);
  font-size: 9.5px;
  font-weight: 600;
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
}

.so-log-phase.p-env {
  color: var(--fm-purple);
  background: var(--fm-purple-soft);
}

.so-log-phase.p-pre {
  color: var(--fm-primary);
  background: var(--fm-primary-soft);
}

.so-log-phase.p-post {
  color: var(--fm-warning);
  background: var(--fm-warning-soft);
}

.so-log-mark {
  flex-shrink: 0;
  width: 10px;
  text-align: center;
  font-size: 11px;
  color: var(--fm-muted);
}

.so-log-mark.warn {
  color: var(--fm-warning);
  font-weight: 700;
}

.so-log-mark.error {
  color: var(--fm-danger);
  font-weight: 700;
}

.so-log-text {
  flex: 1;
  min-width: 0;
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 11px;
  color: var(--fm-text-2);
}

.so-log.warn .so-log-text {
  color: var(--fm-warning);
}

.so-log.error .so-log-text {
  color: var(--fm-danger);
}

.so-vars {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  overflow: hidden;
}

.so-var-row {
  display: flex;
  gap: 10px;
  padding: 6px 10px;
  font-size: 10.5px;
  border-bottom: 1px dashed var(--fm-border);
}

.so-var-row:last-child {
  border-bottom: none;
}

.so-var-key {
  width: 150px;
  flex-shrink: 0;
  color: var(--fm-primary);
  word-break: break-all;
}

.so-var-value {
  flex: 1;
  min-width: 0;
  color: var(--fm-text-2);
  word-break: break-all;
}

.so-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 34px 20px;
  text-align: center;
  border: 1px dashed var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
}

.so-empty-icon {
  font-size: 20px;
  opacity: 0.55;
}

.so-empty-text {
  font-size: 11.5px;
  line-height: 1.7;
  max-width: 340px;
}
</style>
