import { describe, expect, it } from 'vitest'
import { summarizeScriptOutput } from '@/utils/scriptOutput'
import type { ScriptAssertion, ScriptLog } from '@/utils/scriptRunner'

describe('summarizeScriptOutput', () => {
  it('没有日志、断言与错误时不算有输出', () => {
    expect(summarizeScriptOutput({})).toEqual({
      logCount: 0,
      warnCount: 0,
      errorLogCount: 0,
      assertionTotal: 0,
      assertionPassed: 0,
      assertionFailed: 0,
      hasOutput: false,
      durationMs: 0,
    })
  })

  it('统计日志级别与断言通过失败数', () => {
    const logs: ScriptLog[] = [
      { phase: 'env', level: 'log', text: 'env log' },
      { phase: 'pre', level: 'warn', text: 'pre warn' },
      { phase: 'post', level: 'error', text: 'post error' },
    ]
    const assertions: ScriptAssertion[] = [
      { name: '状态码 200', passed: true },
      { name: '字段存在', passed: false, message: '缺少 data.id' },
    ]
    const summary = summarizeScriptOutput({ logs, assertions, durationMs: 12.6 })
    expect(summary.logCount).toBe(3)
    expect(summary.warnCount).toBe(1)
    expect(summary.errorLogCount).toBe(1)
    expect(summary.assertionTotal).toBe(2)
    expect(summary.assertionPassed).toBe(1)
    expect(summary.assertionFailed).toBe(1)
    expect(summary.hasOutput).toBe(true)
    expect(summary.durationMs).toBe(13)
  })

  it('仅脚本错误或仅有耗时都视为有脚本活动', () => {
    expect(summarizeScriptOutput({ error: '前置脚本执行失败' }).hasOutput).toBe(true)
    const onlyMs = summarizeScriptOutput({ durationMs: 3 })
    expect(onlyMs.hasOutput).toBe(false)
    expect(onlyMs.durationMs).toBe(3)
  })
})
