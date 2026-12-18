<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { message } from 'ant-design-vue'
import { CopyOutlined, ReloadOutlined } from '@ant-design/icons-vue'
import { useToolDraft } from '@/composables/useToolDraft'
import { timestampInfo } from '@/tools/calc'
import { copyToClipboard } from '@/utils/clipboard'

const input = useToolDraft('timestamp', 'input', '')
const dateInput = useToolDraft('timestamp', 'date-input', '')
const error = ref('')
// 留空时展示当前时间，按秒刷新
const tick = ref(Date.now())
let timer: ReturnType<typeof setInterval> | undefined

onMounted(() => {
  timer = setInterval(() => {
    if (!input.value.trim()) tick.value = Date.now()
  }, 1000)
})

onBeforeUnmount(() => {
  if (timer) clearInterval(timer)
})

const rows = computed<Array<{ label: string; value: string; clickable: boolean }>>(() => {
  void tick.value
  error.value = ''
  try {
    return timestampInfo(input.value)
      .split('\n')
      .map((line) => {
        const index = line.indexOf('：')
        const label = line.slice(0, index)
        return {
          label,
          value: line.slice(index + 1),
          clickable: label.includes('时间戳'),
        }
      })
  } catch (err) {
    error.value = err instanceof Error ? err.message : String(err)
    return []
  }
})

function fillNow() {
  input.value = String(Math.floor(Date.now() / 1000))
}

function fillNowMs() {
  input.value = String(Date.now())
}

function fromDate() {
  if (!dateInput.value) {
    error.value = '请选择日期时间'
    return
  }
  const date = new Date(dateInput.value)
  if (Number.isNaN(date.getTime())) {
    error.value = '日期时间格式不正确'
    return
  }
  input.value = String(Math.floor(date.getTime() / 1000))
}

function useValue(value: string, clickable: boolean) {
  if (!clickable) return
  const digits = value.replace(/[^\d]/g, '')
  if (!digits) return
  input.value = digits
}

async function copy(value: string) {
  try {
    await copyToClipboard(value)
    message.success('已复制')
  } catch {
    message.error('复制失败')
  }
}
</script>

<template>
  <div class="ts">
    <div class="ts-bar">
      <a-input
        v-model:value="input"
        size="small"
        placeholder="留空表示当前时间，可填秒/毫秒时间戳或 2026-10-23 12:00:00"
        style="width: 400px"
        class="mono"
      />
      <a-button size="small" @click="fillNow"><ReloadOutlined /> 现在（秒）</a-button>
      <a-button size="small" @click="fillNowMs">现在（毫秒）</a-button>
      <span class="ts-divider" />
      <a-input v-model:value="dateInput" type="datetime-local" size="small" style="width: 210px" />
      <a-button size="small" @click="fromDate">日期转时间戳</a-button>
    </div>

    <a-alert v-if="error" type="error" :message="error" show-icon />

    <div class="ts-list">
      <div v-for="row in rows" :key="row.label" class="ts-row">
        <span class="ts-label">{{ row.label }}</span>
        <span
          class="ts-value mono"
          :class="{ clickable: row.clickable }"
          @click="useValue(row.value, row.clickable)"
        >
          {{ row.value }}
        </span>
        <a-button type="link" size="small" @click="copy(row.value)"><CopyOutlined /></a-button>
      </div>
    </div>

    <p class="ts-tip">点击时间戳可将其填入输入框继续换算；留空时展示当前时间，时区跟随本机。</p>
  </div>
</template>

<style scoped>
.ts {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.ts-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  padding: 8px 10px;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
}

.ts-divider {
  width: 1px;
  height: 20px;
  background: var(--fm-border);
  margin: 0 4px;
}

.ts-list {
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
  overflow: hidden;
}

.ts-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 8px 8px 14px;
  border-bottom: 1px solid var(--fm-border);
}

.ts-row:last-child {
  border-bottom: none;
}

.ts-label {
  width: 110px;
  flex-shrink: 0;
  font-size: 12px;
  color: var(--fm-muted);
}

.ts-value {
  flex: 1;
  min-width: 0;
  font-size: 13px;
  word-break: break-all;
}

.ts-value.clickable {
  cursor: pointer;
}

.ts-value.clickable:hover {
  color: var(--fm-primary);
}

.ts-tip {
  margin: 0;
  font-size: 12px;
  color: var(--fm-muted);
}
</style>
