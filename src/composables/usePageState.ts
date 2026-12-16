import { onScopeDispose, ref, watch, type Ref } from 'vue'

/**
 * 页面状态持久化：把筛选、分页、选中项、配置草稿等轻量 UI 状态存到
 * sessionStorage（默认，窗口生命周期）或 localStorage（跨启动保留）。
 *
 * 约定：
 * - 只存小体积、可 JSON 序列化的状态；单 key 默认上限 64KB，超限直接跳过写入
 * - 不存响应正文、Token、Cookie、环境变量值等敏感或大体积数据
 * - 读取与写入异常（隐私模式 / 存储不可用）一律静默降级，不影响页面功能
 */
export type PageStateScope = 'session' | 'local'

export interface PageStateOptions {
  scope?: PageStateScope
  version?: number
  maxBytes?: number
}

const KEY_PREFIX = 'astroman:page:'
const DEFAULT_MAX_BYTES = 64 * 1024

function storageOf(scope: PageStateScope): Storage | null {
  try {
    const store = scope === 'local' ? globalThis.localStorage : globalThis.sessionStorage
    return store ?? null
  } catch {
    return null
  }
}

export function pageStateKey(key: string): string {
  return `${KEY_PREFIX}${key}`
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return Object.prototype.toString.call(value) === '[object Object]'
}

function cloneDefaults<T>(value: T): T {
  try {
    return JSON.parse(JSON.stringify(value)) as T
  } catch {
    return value
  }
}

/** 对象类型共享一份深拷贝默认值并补齐新增字段，避免旧状态缺键 */
export function mergePageState<T>(defaults: T, stored: unknown): T {
  if (stored === undefined || stored === null) return cloneDefaults(defaults)
  if (isPlainObject(defaults) && isPlainObject(stored)) {
    return { ...cloneDefaults(defaults), ...stored } as T
  }
  return stored as T
}

export function readPageState<T>(key: string, defaults: T, options: PageStateOptions = {}): T {
  const store = storageOf(options.scope ?? 'session')
  if (!store) return cloneDefaults(defaults)
  try {
    const raw = store.getItem(pageStateKey(key))
    if (!raw) return cloneDefaults(defaults)
    const parsed = JSON.parse(raw) as { version?: number; data?: unknown }
    if ((options.version ?? 1) !== (parsed?.version ?? 1)) return cloneDefaults(defaults)
    return mergePageState(defaults, parsed.data)
  } catch {
    return cloneDefaults(defaults)
  }
}

export function writePageState<T>(key: string, value: T, options: PageStateOptions = {}): boolean {
  const store = storageOf(options.scope ?? 'session')
  if (!store) return false
  try {
    const raw = JSON.stringify({ version: options.version ?? 1, data: value })
    if (raw.length > (options.maxBytes ?? DEFAULT_MAX_BYTES)) return false
    store.setItem(pageStateKey(key), raw)
    return true
  } catch {
    return false
  }
}

export function clearPageState(key: string, scope: PageStateScope = 'session'): void {
  const store = storageOf(scope)
  if (!store) return
  try {
    store.removeItem(pageStateKey(key))
  } catch {
    // 忽略存储失败
  }
}

/** 响应式页面状态：读取已保存值，修改后防抖写回；组件销毁时落盘 */
export function usePageState<T>(
  key: string,
  defaults: T,
  options: PageStateOptions = {},
): Ref<T> {
  const state = ref(readPageState(key, defaults, options)) as Ref<T>
  let timer: ReturnType<typeof setTimeout> | undefined
  const flush = () => {
    if (timer) {
      clearTimeout(timer)
      timer = undefined
    }
    writePageState(key, state.value, options)
  }
  watch(
    state,
    () => {
      if (timer) clearTimeout(timer)
      timer = setTimeout(() => {
        timer = undefined
        writePageState(key, state.value, options)
      }, 160)
    },
    { deep: true },
  )
  onScopeDispose(flush)
  return state
}

export interface PageStateWriter {
  schedule: () => void
  flush: () => void
  cancel: () => void
}

/**
 * 手动管理写入时机：用于 reactive 对象（如压测配置）这类不便直接替换 ref 的场景。
 * 调用方在 watch 里调 schedule()，组件销毁时自动 flush。
 */
export function usePageStateWriter<T>(
  key: string,
  getValue: () => T,
  options: PageStateOptions = {},
  delayMs = 200,
): PageStateWriter {
  let timer: ReturnType<typeof setTimeout> | undefined
  const flush = () => {
    if (timer) {
      clearTimeout(timer)
      timer = undefined
    }
    writePageState(key, getValue(), options)
  }
  const cancel = () => {
    if (timer) {
      clearTimeout(timer)
      timer = undefined
    }
  }
  const schedule = () => {
    if (timer) clearTimeout(timer)
    timer = setTimeout(() => {
      timer = undefined
      writePageState(key, getValue(), options)
    }, delayMs)
  }
  onScopeDispose(flush)
  return { schedule, flush, cancel }
}
