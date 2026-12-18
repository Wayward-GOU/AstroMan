<template>
  <button
    class="buddy"
    :class="{ 'is-dragging': dragging, 'is-pressed': pressed }"
    :style="style"
    type="button"
    :title="hint"
    aria-label="打开航仔（可拖动位置）"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerUp"
    @pointercancel="onPointerCancel"
    @click="onClick"
  >
    <span class="buddy-avatar">
      <img class="buddy-art" :src="buddyArt" alt="" draggable="false" />
    </span>
  </button>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import buddyArt from '@/assets/buddy.png'

const emit = defineEmits<{ open: [] }>()

const STORAGE_KEY = 'astroman.buddy.pos'
/** 收纳后的圆形入口尺寸：平时贴边，只占一个头像位，不再挡住页面按钮 */
const SIZE = 46
const EDGE = 12

const pos = reactive({ x: 0, y: 0 })
const dragging = ref(false)
const pressed = ref(false)

let pointerId = -1
let startX = 0
let startY = 0
let originX = 0
let originY = 0
let moved = false
let suppressClick = false

const hint = '航仔 · 点击打开，按住可拖动'
const style = computed(() => ({
  transform: `translate3d(${pos.x}px, ${pos.y}px, 0)`,
}))

function clampPos(x: number, y: number) {
  const maxX = Math.max(EDGE, window.innerWidth - SIZE - EDGE)
  const maxY = Math.max(EDGE, window.innerHeight - SIZE - EDGE)
  return { x: Math.min(Math.max(EDGE, x), maxX), y: Math.min(Math.max(EDGE, y), maxY) }
}

/** 默认贴在右侧偏下，像编辑器里的侧边入口，避开主操作区 */
function defaultPos() {
  return {
    x: window.innerWidth - SIZE - EDGE,
    y: Math.round(window.innerHeight * 0.64),
  }
}

function persist() {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ x: pos.x, y: pos.y }))
  } catch {
    // 存不下就只在本次会话生效
  }
}

function restore() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (raw) {
      const saved = JSON.parse(raw) as { x?: number; y?: number }
      if (typeof saved.x === 'number' && typeof saved.y === 'number') {
        // 旧版 72×121 的位置直接收敛进当前尺寸的安全范围
        const next = clampPos(saved.x, saved.y)
        pos.x = next.x
        pos.y = next.y
        return
      }
    }
  } catch {
    // 数据坏了就回默认位置
  }
  const next = defaultPos()
  pos.x = next.x
  pos.y = next.y
}

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0) return
  pointerId = event.pointerId
  startX = event.clientX
  startY = event.clientY
  originX = pos.x
  originY = pos.y
  moved = false
  pressed.value = true
  try {
    ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
  } catch {
    // 合成事件或指针已失效时捕获会抛错，退化为普通拖拽
  }
}

function onPointerMove(event: PointerEvent) {
  if (!pressed.value || event.pointerId !== pointerId) return
  const dx = event.clientX - startX
  const dy = event.clientY - startY
  // 手抖 4px 内仍算点击，避免轻点时误判成拖拽
  if (!moved && Math.abs(dx) + Math.abs(dy) > 4) {
    moved = true
    dragging.value = true
  }
  if (!moved) return
  const next = clampPos(originX + dx, originY + dy)
  pos.x = next.x
  pos.y = next.y
}

function onPointerUp(event: PointerEvent) {
  if (event.pointerId !== pointerId) return
  const wasDragging = moved
  pressed.value = false
  dragging.value = false
  pointerId = -1
  moved = false
  if (wasDragging) {
    suppressClick = true
    persist()
  }
}

function onPointerCancel(event: PointerEvent) {
  if (event.pointerId !== pointerId) return
  pressed.value = false
  dragging.value = false
  pointerId = -1
  moved = false
}

/** 拖拽结束后浏览器仍会补发 click，忽略它；键盘回车/空格走 click 正常打开 */
function onClick() {
  if (suppressClick) {
    suppressClick = false
    return
  }
  emit('open')
}

function onResize() {
  const next = clampPos(pos.x, pos.y)
  pos.x = next.x
  pos.y = next.y
}

onMounted(() => {
  restore()
  window.addEventListener('resize', onResize)
})

onBeforeUnmount(() => {
  window.removeEventListener('resize', onResize)
})
</script>

<style scoped>
.buddy {
  position: fixed;
  left: 0;
  top: 0;
  z-index: 900;
  width: 46px;
  height: 46px;
  padding: 0;
  border-radius: 50%;
  border: 1px solid var(--glass-card-border);
  background: var(--glass-card-bg);
  box-shadow: var(--glass-shadow);
  -webkit-backdrop-filter: blur(var(--glass-blur));
  backdrop-filter: blur(var(--glass-blur, 16px));
  cursor: pointer;
  touch-action: none;
  user-select: none;
  -webkit-user-select: none;
  will-change: transform;
  transition:
    box-shadow 0.18s ease,
    border-color 0.18s ease;
}

.buddy:hover {
  border-color: var(--glass-hover-border);
  box-shadow: var(--glass-glow), var(--glass-shadow);
}

.buddy:focus-visible {
  outline: 2px solid var(--fm-primary);
  outline-offset: 3px;
}

.buddy.is-dragging {
  cursor: grabbing;
}

.buddy-avatar {
  position: absolute;
  inset: 3px;
  border-radius: 50%;
  overflow: hidden;
  display: block;
  background: var(--glass-primary-soft);
  transform: scale(1);
  transition: transform 0.18s cubic-bezier(0.22, 0.9, 0.3, 1.2);
}

.buddy:hover .buddy-avatar {
  transform: scale(1.06);
}

.buddy.is-pressed .buddy-avatar {
  transform: scale(0.96);
}

.buddy-art {
  width: 100%;
  height: 100%;
  display: block;
  object-fit: cover;
  /* 72×121 的立绘裁到头部特写，缩成小圆入口后仍能认出是航仔 */
  object-position: 50% 6%;
  user-select: none;
  -webkit-user-drag: none;
  pointer-events: none;
}

/* 动效关闭时保持静态，不做缩放反馈 */
:global(html[data-motion='off']) .buddy,
:global(html[data-motion='off']) .buddy-avatar {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .buddy,
  .buddy-avatar {
    transition: none;
  }
}
</style>