import type { ScriptAssertion, ScriptLog, ScriptPhase } from '@/utils/scriptRunner'

export interface ScriptOutputSummary {
  logCount: number
  warnCount: number
  errorLogCount: number
  assertionTotal: number
  assertionPassed: number
  assertionFailed: number
  hasOutput: boolean
  durationMs: number
}

/** 脚本阶段短标签：用于日志行、详情面板里区分环境 / 前置 / 后置 */
export const SCRIPT_PHASE_SHORT: Record<ScriptPhase, string> = {
  env: '环境',
  pre: '前置',
  post: '后置',
}

export function summarizeScriptOutput(input: {
  logs?: ScriptLog[]
  assertions?: ScriptAssertion[]
  error?: string
  durationMs?: number
}): ScriptOutputSummary {
  const logs = input.logs ?? []
  const assertions = input.assertions ?? []
  const assertionPassed = assertions.filter((item) => item.passed).length
  const durationMs = Math.max(0, Math.round(input.durationMs ?? 0))
  return {
    logCount: logs.length,
    warnCount: logs.filter((item) => item.level === 'warn').length,
    errorLogCount: logs.filter((item) => item.level === 'error').length,
    assertionTotal: assertions.length,
    assertionPassed,
    assertionFailed: assertions.length - assertionPassed,
    hasOutput: logs.length > 0 || assertions.length > 0 || Boolean(input.error?.trim()),
    durationMs,
  }
}
