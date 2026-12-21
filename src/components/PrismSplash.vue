<script setup lang="ts">
import { onBeforeUnmount, onMounted } from 'vue'

/**
 * 1 秒棱镜开屏：淡彩柔光 + 一道斜向棱镜光束扫过玻璃 Logo。
 * 纯装饰、pointer-events: none，不阻塞任何点击；动效关闭或系统减弱动效时直接跳过。
 * 生命周期由父组件控制（v-if），到点 emit('done') 后移除。
 */
const emit = defineEmits<{ (e: 'done'): void }>()

let timer: number | undefined

function motionAllowed(): boolean {
  if (document.documentElement.dataset.motion === 'off') return false
  try {
    return !window.matchMedia('(prefers-reduced-motion: reduce)').matches
  } catch {
    return true
  }
}

onMounted(() => {
  if (!motionAllowed()) {
    emit('done')
    return
  }
  timer = window.setTimeout(() => emit('done'), 1040)
})

onBeforeUnmount(() => {
  if (timer) window.clearTimeout(timer)
})
</script>

<template>
  <div class="prism-splash" aria-hidden="true">
    <div class="prism-stage">
      <div class="prism-halo" />
      <div class="prism-beam" />
      <div class="prism-logo">
        <img src="/logo.png" alt="" />
      </div>
      <div class="prism-word">
        AstroMan
        <small>Prism Glass</small>
      </div>
    </div>
  </div>
</template>