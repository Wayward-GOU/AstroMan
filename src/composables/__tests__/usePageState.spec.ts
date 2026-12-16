import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick } from 'vue'
import {
  clearPageState,
  mergePageState,
  pageStateKey,
  readPageState,
  usePageState,
  writePageState,
} from '@/composables/usePageState'

class MemoryStorage implements Storage {
  private data = new Map<string, string>()

  get length() {
    return this.data.size
  }

  clear() {
    this.data.clear()
  }

  getItem(key: string) {
    return this.data.has(key) ? (this.data.get(key) as string) : null
  }

  key(index: number) {
    return Array.from(this.data.keys())[index] ?? null
  }

  removeItem(key: string) {
    this.data.delete(key)
  }

  setItem(key: string, value: string) {
    this.data.set(key, String(value))
  }
}

describe('usePageState 持久化', () => {
  let session: MemoryStorage
  let local: MemoryStorage

  beforeEach(() => {
    session = new MemoryStorage()
    local = new MemoryStorage()
    vi.stubGlobal('sessionStorage', session)
    vi.stubGlobal('localStorage', local)
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('未存过时返回默认值', () => {
    expect(readPageState('missing', { page: 1, keyword: '' })).toEqual({ page: 1, keyword: '' })
  })

  it('读写往返并自动补齐对象中缺失的新字段', () => {
    writePageState('pools', { page: 3 })
    expect(readPageState('pools', { page: 1, keyword: '', status: '' })).toEqual({
      page: 3,
      keyword: '',
      status: '',
    })
  })

  it('版本不一致时丢弃旧数据', () => {
    writePageState('report', { page: 4 }, { version: 1 })
    expect(readPageState('report', { page: 1 }, { version: 2 })).toEqual({ page: 1 })
  })

  it('损坏的 JSON 静默回退到默认值', () => {
    session.setItem(pageStateKey('broken'), '{not-json')
    expect(readPageState('broken', { ok: true })).toEqual({ ok: true })
  })

  it('超过体积上限拒绝写入', () => {
    const huge = { text: 'x'.repeat(2048) }
    expect(writePageState('huge', huge, { maxBytes: 512 })).toBe(false)
    expect(readPageState('huge', { text: '' })).toEqual({ text: '' })
  })

  it('session 与 local 作用域互不干扰', () => {
    writePageState('scope', { value: 'session' })
    writePageState('scope', { value: 'local' }, { scope: 'local' })
    expect(readPageState('scope', { value: '' })).toEqual({ value: 'session' })
    expect(readPageState('scope', { value: '' }, { scope: 'local' })).toEqual({ value: 'local' })
  })

  it('clearPageState 清除指定键', () => {
    writePageState('clear-me', { page: 2 })
    clearPageState('clear-me')
    expect(readPageState('clear-me', { page: 1 })).toEqual({ page: 1 })
  })

  it('存储不可用时安全降级', () => {
    vi.stubGlobal('sessionStorage', undefined)
    expect(readPageState('offline', { page: 1 })).toEqual({ page: 1 })
    expect(writePageState('offline', { page: 2 })).toBe(false)
  })

  it('mergePageState 对非对象值直接采用已存值', () => {
    expect(mergePageState(50, 100)).toBe(100)
    expect(mergePageState<string | null>(null, 'abc')).toBe('abc')
  })

  it('usePageState 防抖写回并在作用域销毁时落盘', async () => {
    vi.useFakeTimers()
    const scope = effectScope()
    const state = scope.run(() => usePageState('reactive', { keyword: '' }))!
    state.value.keyword = 'abc'
    await nextTick()
    expect(readPageState('reactive', { keyword: '' })).toEqual({ keyword: '' })
    vi.advanceTimersByTime(200)
    expect(readPageState('reactive', { keyword: '' })).toEqual({ keyword: 'abc' })

    state.value.keyword = 'def'
    scope.stop()
    expect(readPageState('reactive', { keyword: '' })).toEqual({ keyword: 'def' })
  })
})
