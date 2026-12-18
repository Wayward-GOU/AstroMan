import type { Ref } from 'vue'
import { usePageState } from './usePageState'

/**
 * 工具箱草稿：按工具 id + 字段名把输入内容存到 sessionStorage。
 * 切到别的页面、或在工具箱内切换工具再回来时，之前填的内容仍然在。
 */
export function useToolDraft<T>(toolId: string, field: string, defaults: T): Ref<T> {
  return usePageState(`tools.${toolId}.${field}`, defaults)
}
