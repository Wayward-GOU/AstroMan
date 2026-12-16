import { describe, expect, it } from 'vitest'
import {
  buildAutomationFlow,
  normalizeCaseKind,
  parseSuiteFlowConfig,
  patchSuiteConfigJson,
  type FlowCaseInput,
} from '@/utils/automationFlow'

function caseInput(overrides: Partial<FlowCaseInput> & { id: number; name: string }): FlowCaseInput {
  return {
    kind: 'request',
    enabled: true,
    dependsOn: '',
    datasetId: null,
    tags: '',
    retries: 0,
    retryOnFailure: false,
    continueOnFailure: false,
    sortOrder: overrides.id,
    ...overrides,
  }
}

describe('套件配置解析与合并', () => {
  it('空配置返回默认值', () => {
    const config = parseSuiteFlowConfig('')
    expect(config).toEqual({
      failFast: false,
      cookieMode: 'shared',
      suiteTimeoutSec: 0,
      teardownFailureFatal: true,
    })
  })

  it('解析已配置字段并识别非法 JSON', () => {
    const config = parseSuiteFlowConfig(
      JSON.stringify({ failFast: true, cookieMode: 'isolated', suiteTimeoutSec: 120, teardownFailureFatal: false }),
    )
    expect(config.failFast).toBe(true)
    expect(config.cookieMode).toBe('isolated')
    expect(config.suiteTimeoutSec).toBe(120)
    expect(config.teardownFailureFatal).toBe(false)

    const broken = parseSuiteFlowConfig('{bad')
    expect(broken.parseError).toBeTruthy()
    expect(broken.failFast).toBe(false)
  })

  it('patchSuiteConfigJson 保留未识别字段并格式化输出', () => {
    const raw = JSON.stringify({ failFast: false, customFlag: 'keep-me', nested: { a: 1 } })
    const next = patchSuiteConfigJson(raw, { failFast: true, cookieMode: 'isolated' })
    expect(JSON.parse(next)).toEqual({
      failFast: true,
      customFlag: 'keep-me',
      nested: { a: 1 },
      cookieMode: 'isolated',
    })
    expect(patchSuiteConfigJson('', { failFast: true })).toBe('{\n  "failFast": true\n}')
    expect(() => patchSuiteConfigJson('[1,2]', {})).toThrow()
  })
})

describe('buildAutomationFlow 流程图模型', () => {
  it('按 sortOrder 排序并生成禁用、重试、数据集与依赖信息', () => {
    const model = buildAutomationFlow({
      suite: {
        envId: 1,
        configJson: JSON.stringify({ failFast: true, cookieMode: 'isolated', suiteTimeoutSec: 60 }),
        setupScript: 'print("setup")',
        teardownScript: '',
      },
      envName: '开发环境',
      cases: [
        caseInput({
          id: 2,
          name: '用户查询',
          sortOrder: 2,
          kind: 'python',
          retryOnFailure: true,
          retries: 2,
          dependsOn: '1',
          datasetId: 7,
        }),
        caseInput({ id: 1, name: '登录', sortOrder: 1, kind: 'http' }),
        caseInput({ id: 3, name: '旧用例', sortOrder: 3, enabled: false }),
      ],
      datasets: [{ id: 7, name: '用户账号', rowCount: 4 }],
    })

    expect(model.cases.map((item) => item.name)).toEqual(['登录', '用户查询', '旧用例'])
    expect(model.cases[0].kind).toBe('request')
    expect(model.cases[0].kindLabel).toBe('HTTP')
    expect(model.cases[1].badges).toContain('数据集 ×4 行')
    expect(model.cases[1].badges).toContain('重试 ×2')
    expect(model.cases[1].badges).toContain('依赖 #1')
    expect(model.cases[2].status).toBe('disabled')
    expect(model.setup.configured).toBe(true)
    expect(model.teardown.configured).toBe(false)
    expect(model.prepare.chips).toContain('失败即停')
    expect(model.prepare.chips).toContain('Cookie 隔离')
    expect(model.prepare.chips).toContain('总超时 60s')
    expect(model.counts).toMatchObject({ total: 3, enabled: 2, disabled: 1 })
    expect(model.counts.byKind.request).toBe(1)
    expect(model.counts.byKind.python).toBe(1)
  })

  it('依赖不存在、依赖排在后面或依赖已禁用时给出告警', () => {
    const model = buildAutomationFlow({
      suite: {},
      cases: [
        caseInput({ id: 1, name: 'A', sortOrder: 1, dependsOn: '99' }),
        caseInput({ id: 2, name: 'B', sortOrder: 2, dependsOn: '3' }),
        caseInput({ id: 3, name: 'C', sortOrder: 3, dependsOn: '4' }),
        caseInput({ id: 4, name: 'D', sortOrder: 4, enabled: false }),
      ],
    })

    expect(model.warnings.some((item) => item.includes('用例 #99 不存在'))).toBe(true)
    expect(model.warnings.some((item) => item.includes('排在当前用例之后'))).toBe(true)
    expect(model.warnings.some((item) => item.includes('已禁用'))).toBe(true)
  })

  it('汇总多行数据集运行状态，未记录用例在运行结束后标注跳过', () => {
    const model = buildAutomationFlow({
      suite: {},
      cases: [
        caseInput({ id: 1, name: '登录', sortOrder: 1 }),
        caseInput({ id: 2, name: '下单', sortOrder: 2, datasetId: 5 }),
        caseInput({ id: 3, name: '未执行', sortOrder: 3 }),
        caseInput({ id: 4, name: '禁用', sortOrder: 4, enabled: false }),
      ],
      datasets: [{ id: 5, name: '订单数据', rowCount: 2 }],
      run: { status: 'failed', total: 4, passed: 2, failed: 1, skipped: 1, errored: 0, durationMs: 3200 },
      runCases: [
        { id: 11, caseId: 1, name: '登录', status: 'passed', attempts: 1, durationMs: 100 },
        { id: 12, caseId: 2, name: '下单', status: 'passed', attempts: 1, durationMs: 120 },
        { id: 13, caseId: 2, name: '下单', status: 'failed', attempts: 2, durationMs: 200 },
      ],
    })

    expect(model.cases[0].status).toBe('passed')
    expect(model.cases[1].status).toBe('failed')
    expect(model.cases[1].attempts).toBe(2)
    expect(model.cases[1].badges).toContain('1/2 通过')
    expect(model.cases[1].badges).toContain('尝试 ×2')
    expect(model.cases[2].status).toBe('skipped')
    expect(model.cases[3].status).toBe('disabled')
    expect(model.finish.status).toBe('failed')
    expect(model.finish.subtitle).toContain('通过 2')
    expect(model.hasRun).toBe(true)
  })

  it('套件钩子结果从 [setup] / [teardown] 运行记录中读取', () => {
    const model = buildAutomationFlow({
      suite: { setupScript: 'before()', teardownScript: 'after()' },
      cases: [caseInput({ id: 1, name: '登录' })],
      run: { status: 'passed', total: 1, passed: 1, failed: 0, skipped: 0, errored: 0 },
      runCases: [
        { id: 1, caseId: null, name: '[setup] 套件初始化', status: 'passed', durationMs: 20 },
        { id: 2, caseId: 1, name: '登录', status: 'passed', durationMs: 30 },
        { id: 3, caseId: null, name: '[teardown] 套件清理', status: 'failed', durationMs: 10 },
      ],
    })
    expect(model.setup.status).toBe('passed')
    expect(model.teardown.status).toBe('failed')
    expect(model.cases[0].status).toBe('passed')
  })

  it('没有启用用例时给出告警', () => {
    const model = buildAutomationFlow({
      suite: {},
      cases: [caseInput({ id: 1, name: 'A', enabled: false })],
    })
    expect(model.counts.enabled).toBe(0)
    expect(model.warnings.some((item) => item.includes('没有启用的用例'))).toBe(true)
  })

  it('normalizeCaseKind 兼容旧 http 类型', () => {
    expect(normalizeCaseKind('HTTP')).toBe('request')
    expect(normalizeCaseKind('python')).toBe('python')
    expect(normalizeCaseKind('stress')).toBe('stress')
    expect(normalizeCaseKind('other')).toBe('unknown')
  })
})
