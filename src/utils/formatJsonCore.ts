import {
  maskBigNumbers,
  parseLooseJson,
  restoreBigNumbers,
  type LooseRepair,
} from './looseJson'

export interface JsonFormatCoreResult {
  text: string
  repairs: LooseRepair[]
}

/**
 * 纯同步 JSON 格式化核心：主线程兜底与 Worker 共用同一套逻辑。
 *
 * - 大整数先用占位符保护，格式化后还原原样，避免 19 位 ID 被 double 截断
 * - 严格 JSON 解析失败后走宽松解析（单引号、尾逗号、缺少逗号、注释、全角标点等）
 * - 宽松解析失败时保留带行列位置的中文错误信息
 */
export function formatJsonText(text: string): JsonFormatCoreResult {
  const masked = maskBigNumbers(text)
  let value: unknown
  let repairs: LooseRepair[] = []
  try {
    value = JSON.parse(masked.text)
  } catch {
    try {
      const loose = parseLooseJson(masked.text)
      value = loose.value
      repairs = [...loose.repairs]
    } catch (maskedError) {
      if (!masked.literals.length) throw maskedError
      // 占位符会改变列号，优先用原文重新解析以拿到准确行列
      const loose = parseLooseJson(text)
      value = loose.value
      repairs = [...loose.repairs]
    }
  }
  if (masked.literals.length && !repairs.includes('bigNumber')) repairs.push('bigNumber')
  const formatted = JSON.stringify(value, null, 2)
  return { text: restoreBigNumbers(formatted, masked), repairs }
}
