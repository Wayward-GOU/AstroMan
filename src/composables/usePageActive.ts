import { onActivated, onBeforeUnmount, onDeactivated, onMounted } from 'vue'

/**
 * 统一页面激活生命周期：
 * - 首次挂载触发一次 onActive；
 * - 被 keep-alive 缓存后切走触发 onInactive，切回触发 onActive；
 * - 未命中 keep-alive 的页面只在挂载/卸载时各触发一次，行为与普通生命周期一致。
 *
 * 首次挂载时 Vue 会先调 onMounted 再调 onActivated，这里用 active 标记去重。
 */
export function usePageActive(onActive: () => void, onInactive?: () => void) {
  let active = false
  const activate = () => {
    if (active) return
    active = true
    onActive()
  }
  const deactivate = () => {
    if (!active) return
    active = false
    onInactive?.()
  }

  onMounted(activate)
  onActivated(activate)
  onDeactivated(deactivate)
  onBeforeUnmount(deactivate)

  return {
    isActive: () => active,
    activate,
    deactivate,
  }
}
