<script setup lang="ts">
import { computed } from 'vue'
import { message } from 'ant-design-vue'
import { CopyOutlined, FileTextOutlined } from '@ant-design/icons-vue'
import { copyToClipboard } from '@/utils/clipboard'

const props = withDefaults(
  defineProps<{
    text?: string
    title?: string
    emptyText?: string
    maxHeight?: number
  }>(),
  {
    text: '',
    title: '',
    emptyText: '暂无日志输出',
    maxHeight: 280,
  },
)

const lines = computed(() => {
  const raw = props.text.replace(/\s+$/, '')
  return raw ? raw.split(/\r?\n/) : []
})

async function copy() {
  if (!props.text) return
  try {
    await copyToClipboard(props.text)
    message.success('日志已复制')
  } catch (error) {
    message.error(String(error))
  }
}
</script>

<template>
  <div class="code-log">
    <div class="cl-head">
      <span class="cl-title">
        <FileTextOutlined />
        <span>{{ title || '日志' }}</span>
        <span v-if="lines.length" class="cl-count mono">{{ lines.length }} 行</span>
      </span>
      <a-button v-if="lines.length" type="text" size="small" class="cl-copy" @click="copy">
        <template #icon><CopyOutlined /></template>
        复制
      </a-button>
    </div>
    <div v-if="lines.length" class="cl-body" :style="{ maxHeight: `${maxHeight}px` }">
      <div v-for="(line, index) in lines" :key="index" class="cl-row">
        <span class="cl-ln mono">{{ index + 1 }}</span>
        <span class="cl-text mono">{{ line || ' ' }}</span>
      </div>
    </div>
    <div v-else class="cl-empty">{{ emptyText }}</div>
  </div>
</template>

<style scoped>
.code-log {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-code-bg);
  overflow: hidden;
  min-width: 0;
}

.cl-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 30px;
  padding: 2px 6px 2px 10px;
  border-bottom: 1px solid var(--fm-border);
  background: var(--fm-surface-alt);
}

.cl-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-text-2);
  min-width: 0;
}

.cl-title > .anticon {
  color: var(--fm-muted);
  font-size: 11px;
}

.cl-count {
  padding: 0 6px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  font-size: 9.5px;
  font-weight: 500;
  color: var(--fm-muted);
  line-height: 16px;
}

.cl-copy {
  flex-shrink: 0;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.cl-body {
  overflow: auto;
  padding: 6px 0;
}

.cl-row {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 1px 10px 1px 0;
  line-height: 1.65;
}

.cl-row:hover {
  background: var(--fm-surface-alt);
}

.cl-ln {
  width: 34px;
  flex-shrink: 0;
  padding-right: 4px;
  text-align: right;
  font-size: 10px;
  color: var(--fm-muted);
  user-select: none;
  opacity: 0.75;
}

.cl-text {
  flex: 1;
  min-width: 0;
  font-size: 11px;
  color: var(--fm-text-2);
  white-space: pre-wrap;
  word-break: break-word;
}

.cl-empty {
  padding: 16px 12px;
  text-align: center;
  font-size: 11px;
  color: var(--fm-muted);
}
</style>
