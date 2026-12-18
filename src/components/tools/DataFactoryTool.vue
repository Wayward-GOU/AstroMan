<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { message } from 'ant-design-vue'
import {
  CopyOutlined,
  DeleteOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons-vue'
import CodeArea from '@/components/CodeArea.vue'
import SplitLayoutSwitch from '@/components/split/SplitLayoutSwitch.vue'
import SplitPane from '@/components/split/SplitPane.vue'
import { useSplitLayout } from '@/composables/useSplitLayout'
import { useToolDraft } from '@/composables/useToolDraft'
import {
  DATA_FACTORY_PRESETS,
  DATA_FACTORY_TOKENS,
  generateFromTemplate,
  type FactoryFormat,
} from '@/tools/datafactory'
import { copyToClipboard } from '@/utils/clipboard'

const { direction, isVertical, setDirection, ratioKey } = useSplitLayout('astroman:tools:datafactory')

const template = useToolDraft('data-factory', 'template', DATA_FACTORY_PRESETS[0].template)
const count = useToolDraft<number>('data-factory', 'count', 5)
const format = useToolDraft<FactoryFormat>('data-factory', 'format', 'json')
const autoFill = useToolDraft('data-factory', 'auto-fill', true)
const output = ref('')
const error = ref('')
const activePreset = ref(DATA_FACTORY_PRESETS[0].id)

const placeholderCount = computed(() => (template.value.match(/\{\{\s*[^{}]+?\s*\}\}/g) ?? []).length)

const outputStats = computed(() => {
  if (!output.value) return ''
  return `${output.value.split('\n').length} 行 · ${output.value.length} 字符`
})

function run(notify = false) {
  error.value = ''
  try {
    output.value = generateFromTemplate(template.value, {
      count: count.value,
      format: format.value,
      autoFill: autoFill.value,
    })
    if (notify) message.success(`已生成 ${count.value} 条数据`)
  } catch (err) {
    output.value = ''
    error.value = err instanceof Error ? err.message : String(err)
  }
}

function applyPreset(id: string) {
  const preset = DATA_FACTORY_PRESETS.find((item) => item.id === id)
  if (!preset) return
  activePreset.value = id
  template.value = preset.template
  if (preset.count) count.value = preset.count
  run()
}

function setTemplateValue(value: string) {
  template.value = value
  activePreset.value = ''
  run()
}

function clearAll() {
  template.value = ''
  output.value = ''
  error.value = ''
  activePreset.value = ''
}

async function copyOutput() {
  if (!output.value) return
  try {
    await copyToClipboard(output.value)
    message.success('已复制生成结果')
  } catch {
    message.error('复制失败，请手动选择文本')
  }
}

async function copyToken(token: string) {
  try {
    await copyToClipboard(token)
    message.success(`已复制 ${token}`)
  } catch {
    message.error('复制失败')
  }
}

watch([count, format, autoFill], () => {
  if (template.value.trim()) run()
})

run()
</script>

<template>
  <div class="df">
    <div class="df-toolbar">
      <div class="df-presets">
        <span class="df-label">预设</span>
        <button
          v-for="preset in DATA_FACTORY_PRESETS"
          :key="preset.id"
          type="button"
          class="df-preset"
          :class="{ active: activePreset === preset.id }"
          :title="preset.hint"
          @click="applyPreset(preset.id)"
        >
          {{ preset.name }}
        </button>
      </div>
      <div class="df-actions">
        <span class="df-field">
          <span class="df-label">数量</span>
          <a-input-number v-model:value="count" size="small" :min="1" :max="500" :style="{ width: '84px' }" />
        </span>
        <span class="df-field">
          <span class="df-label">格式</span>
          <a-select v-model:value="format" size="small" :style="{ width: '112px' }">
            <a-select-option value="json">JSON</a-select-option>
            <a-select-option value="jsonl">JSON Lines</a-select-option>
            <a-select-option value="csv">CSV</a-select-option>
          </a-select>
        </span>
        <a-tooltip title="空字符串 / null 字段按字段名自动生成，例如 mobile → 手机号、idCard → 身份证、bankCard → 银行卡">
          <a-checkbox v-model:checked="autoFill" class="df-auto">按字段名自动填充</a-checkbox>
        </a-tooltip>
        <SplitLayoutSwitch :model-value="direction" @update:model-value="setDirection" />
        <a-button size="small" :disabled="!template.trim()" @click="run()">
          <ReloadOutlined /> 换一批
        </a-button>
        <a-button size="small" @click="clearAll"><DeleteOutlined /> 清空</a-button>
        <a-button type="primary" size="small" @click="run(true)">
          <PlayCircleOutlined /> 生成数据
        </a-button>
      </div>
    </div>

    <div class="df-hint">
      <ThunderboltOutlined />
      <span>
        固定字段原样保留；空字段可按字段名自动识别（mobile / idCard / bankCard），也可写
        <code v-pre>{{phone}}</code>、<code v-pre>{{int:1,100}}</code>
        占位符；引号内外都能识别。
      </span>
      <span class="df-hint-count">{{ placeholderCount }} 个占位符</span>
    </div>

    <a-alert v-if="error" type="error" :message="error" show-icon class="df-error" />

    <SplitPane
      class="df-body"
      :class="{ 'is-vertical': isVertical }"
      :direction="direction"
      :storage-key="ratioKey"
      :min-first="isVertical ? 150 : 260"
      :min-second="isVertical ? 150 : 260"
    >
      <template #first>
        <section class="df-pane">
          <header class="df-head">
            <span>JSON 模板</span>
            <span class="df-stat">每行一个对象，生成时按模板逐条随机</span>
          </header>
          <CodeArea
            :model-value="template"
            fill
            language="json"
            placeholder='例如：{ "phone": "{{phone}}", "status": "ACTIVE" }'
            @update:model-value="setTemplateValue"
          />
        </section>
      </template>
      <template #second>
        <section class="df-pane">
          <header class="df-head">
            <span>生成结果</span>
            <span v-if="outputStats" class="df-stat">{{ outputStats }}</span>
            <a-button type="link" size="small" :disabled="!output" @click="copyOutput">
              <CopyOutlined /> 复制
            </a-button>
          </header>
          <CodeArea
            :model-value="output"
            fill
            readonly
            placeholder="点击「生成数据」查看结果"
          />
        </section>
      </template>
    </SplitPane>

    <a-collapse ghost class="df-tokens">
      <a-collapse-panel key="tokens" header="占位符速查（点击复制）">
        <div class="df-token-grid">
          <button
            v-for="item in DATA_FACTORY_TOKENS"
            :key="item.token"
            type="button"
            class="df-token"
            @click="copyToken(item.token.split(' ')[0])"
          >
            <code>{{ item.token }}</code>
            <span>{{ item.desc }}</span>
          </button>
        </div>
      </a-collapse-panel>
    </a-collapse>
  </div>
</template>

<style scoped>
.df {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.df-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px 14px;
  flex-wrap: wrap;
  padding: 9px 11px;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
}

.df-presets {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  min-width: 0;
}

.df-label {
  font-size: 12px;
  color: var(--fm-muted);
  white-space: nowrap;
}

.df-preset {
  height: 26px;
  padding: 0 10px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  color: var(--fm-text-2);
  font-family: inherit;
  font-size: 11.5px;
  cursor: pointer;
  transition: border-color var(--fm-dur-fast) var(--fm-ease),
    color var(--fm-dur-fast) var(--fm-ease),
    background var(--fm-dur-fast) var(--fm-ease);
}

.df-preset:hover {
  border-color: var(--fm-primary);
  color: var(--fm-primary);
}

.df-preset.active {
  border-color: var(--fm-primary);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-weight: 600;
}

.df-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  margin-left: auto;
}

.df-field {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.df-auto {
  font-size: 11.5px;
  color: var(--fm-text-2);
  white-space: nowrap;
}

.df-hint {
  display: flex;
  align-items: center;
  gap: 7px;
  flex-wrap: wrap;
  padding: 7px 11px;
  border: 1px dashed var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.df-hint code {
  padding: 1px 5px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  font-family: var(--fm-font-mono);
  font-size: 10.5px;
  color: var(--fm-text-2);
}

.df-hint .anticon {
  color: var(--fm-primary);
}

.df-hint-count {
  margin-left: auto;
  font-family: var(--fm-font-mono);
  font-size: 10.5px;
  color: var(--fm-brass-text);
  white-space: nowrap;
}

.df-error {
  margin-bottom: 0;
}

.df-body {
  height: clamp(420px, 58vh, 760px);
  min-height: 0;
}

.df-body.is-vertical {
  height: clamp(520px, 68vh, 900px);
}

.df-pane {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.df-head {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 24px;
  font-size: 12px;
  font-weight: 500;
  color: var(--fm-text-2);
}

.df-stat {
  margin-left: auto;
  font-size: 11px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.df-tokens {
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
}

.df-token-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
  gap: 6px;
}

.df-token {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  padding: 7px 9px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  text-align: left;
  font-family: inherit;
  cursor: pointer;
  transition: border-color var(--fm-dur-fast) var(--fm-ease);
}

.df-token:hover {
  border-color: var(--fm-primary);
}

.df-token code {
  font-family: var(--fm-font-mono);
  font-size: 11px;
  color: var(--fm-primary);
  word-break: break-all;
}

.df-token span {
  font-size: 10.5px;
  color: var(--fm-muted);
}
</style>
