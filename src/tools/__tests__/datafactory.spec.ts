import { describe, expect, it } from 'vitest'
import { DATA_FACTORY_PRESETS, generateFromTemplate } from '../datafactory'
import { validateBankCard, validateIdCard, validatePhone } from '../datagen'

interface UserRecord {
  userId: string
  name: string
  phone: string
  idCard: string
  bankCard: string
  age: number
  vip: boolean
}

describe('数据工厂', () => {
  it('按预设模板生成多条真实有效的数据', () => {
    const preset = DATA_FACTORY_PRESETS.find((item) => item.id === 'user')
    expect(preset).toBeTruthy()
    const rows = JSON.parse(generateFromTemplate(preset!.template, { count: 5 })) as UserRecord[]
    expect(rows).toHaveLength(5)
    rows.forEach((row) => {
      expect(row.phone).toMatch(/^1[3-9]\d{9}$/)
      expect(validatePhone(row.phone).ok).toBe(true)
      expect(validateIdCard(row.idCard).ok).toBe(true)
      expect(validateBankCard(row.bankCard).ok).toBe(true)
      expect(row.age).toBeGreaterThanOrEqual(18)
      expect(row.age).toBeLessThanOrEqual(65)
      expect(typeof row.vip).toBe('boolean')
      expect(row.userId).toMatch(/^[0-9a-f-]{36}$/)
    })
  })

  it('固定字段原样保留，只有占位符随机', () => {
    const template = `{
      "tenantId": 1001,
      "status": "PAID",
      "orderNo": "ORD{{int:100000,999999}}",
      "phone": "{{phone}}"
    }`
    const rows = JSON.parse(generateFromTemplate(template, { count: 4 })) as Array<Record<string, unknown>>
    expect(rows).toHaveLength(4)
    rows.forEach((row) => {
      expect(row.tenantId).toBe(1001)
      expect(row.status).toBe('PAID')
      expect(String(row.orderNo)).toMatch(/^ORD\d{6}$/)
      expect(validatePhone(String(row.phone)).ok).toBe(true)
    })
  })

  it('引号外的占位符也能识别并返回正确类型', () => {
    const output = generateFromTemplate('{"age": {{int:18,60}}, "active": {{bool}}, "name": {{name}}}', {
      count: 1,
    })
    const [row] = JSON.parse(output) as Array<{ age: number; active: boolean; name: string }>
    expect(typeof row.age).toBe('number')
    expect(row.age).toBeGreaterThanOrEqual(18)
    expect(typeof row.active).toBe('boolean')
    expect(typeof row.name).toBe('string')
    expect(row.name.length).toBeGreaterThan(0)
  })

  it('批量手机号、身份证、银行卡互不重复且合法', () => {
    const phones = JSON.parse(generateFromTemplate('"{{phone}}"', { count: 30 })) as string[]
    expect(new Set(phones).size).toBe(30)
    phones.forEach((phone) => expect(validatePhone(phone).ok).toBe(true))

    const cards = JSON.parse(generateFromTemplate('"{{bankcard}}"', { count: 20 })) as string[]
    expect(new Set(cards).size).toBe(20)
    cards.forEach((card) => expect(validateBankCard(card).ok).toBe(true))

    const ids = JSON.parse(generateFromTemplate('"{{idcard}}"', { count: 20 })) as string[]
    expect(new Set(ids).size).toBe(20)
    ids.forEach((id) => expect(validateIdCard(id).ok).toBe(true))
  })

  it('数组占位符一次生成多个值', () => {
    const [row] = JSON.parse(
      generateFromTemplate('{"phones": "{{phones:5}}", "idcards": "{{idcards:2}}", "nums": "{{array:int,3}}"}', {
        count: 1,
      }),
    ) as Array<{ phones: string[]; idcards: string[]; nums: number[] }>
    expect(row.phones).toHaveLength(5)
    expect(new Set(row.phones).size).toBe(5)
    expect(row.idcards).toHaveLength(2)
    expect(row.nums).toHaveLength(3)
    row.nums.forEach((value) => expect(typeof value).toBe('number'))
  })

  it('支持枚举、区间、字符串、日期与嵌套结构', () => {
    const output = generateFromTemplate(
      `{
        "level": "{{enum:V1,V2,V3}}",
        "score": "{{float:0,100,2}}",
        "code": "{{string:6,hex}}",
        "day": "{{date:2024-01-01,2024-12-31}}",
        "nested": { "label": "编号-{{int:1,9}}", "list": ["{{enum:A,B}}", "{{enum:A,B}}"] }
      }`,
      { count: 1 },
    )
    const [row] = JSON.parse(output) as Array<Record<string, any>>
    expect(['V1', 'V2', 'V3']).toContain(row.level)
    expect(row.score).toBeGreaterThanOrEqual(0)
    expect(row.score).toBeLessThanOrEqual(100)
    expect(row.code).toMatch(/^[0-9a-f]{6}$/)
    expect(row.day).toMatch(/^2024-\d{2}-\d{2}$/)
    expect(row.nested.label).toMatch(/^编号-[1-9]$/)
    expect(row.nested.list).toHaveLength(2)
  })

  it('支持 JSON Lines 与 CSV 输出', () => {
    const template = '{"id": "{{int:1,9}}", "phone": "{{phone}}"}'
    const jsonl = generateFromTemplate(template, { count: 3, format: 'jsonl' }).trim().split('\n')
    expect(jsonl).toHaveLength(3)
    jsonl.forEach((line) => expect(JSON.parse(line).phone).toMatch(/^1[3-9]\d{9}$/))

    const csv = generateFromTemplate(template, { count: 3, format: 'csv' }).trim().split('\n')
    expect(csv).toHaveLength(4)
    expect(csv[0]).toBe('id,phone')
  })

  it('模板错误或未知占位符给出清晰提示', () => {
    expect(() => generateFromTemplate('')).toThrow('请输入 JSON 模板')
    expect(() => generateFromTemplate('{bad json}')).toThrow('模板解析失败')
    expect(() => generateFromTemplate('{"x": "{{unknown-token}}"}')).toThrow('未知占位符')
    expect(() => generateFromTemplate('{"price": "{{float:abc,10}}"}')).toThrow('区间参数需要是数字')
  })

  it('空字段或 null 按字段名自动生成手机号、身份证与银行卡', () => {
    const template = `{
      "tenantId": 1001,
      "mobile": "",
      "idCard": null,
      "bankCard": "",
      "userPhone": "",
      "remark": "固定字段保持不变",
      "profile": { "idCardNo": "", "bankAccount": "" }
    }`
    const rows = JSON.parse(generateFromTemplate(template, { count: 4 })) as Array<Record<string, any>>
    expect(rows).toHaveLength(4)
    rows.forEach((row) => {
      expect(row.tenantId).toBe(1001)
      expect(row.remark).toBe('固定字段保持不变')
      expect(validatePhone(row.mobile).ok).toBe(true)
      expect(validatePhone(row.userPhone).ok).toBe(true)
      expect(validateIdCard(row.idCard).ok).toBe(true)
      expect(validateBankCard(row.bankCard).ok).toBe(true)
      expect(validateIdCard(row.profile.idCardNo).ok).toBe(true)
      expect(validateBankCard(row.profile.bankAccount).ok).toBe(true)
    })
  })

  it('关闭 autoFill 时保留空字段原样', () => {
    const template = '{"mobile":"","idCard":null,"name":"张三"}'
    const [row] = JSON.parse(generateFromTemplate(template, { count: 1, autoFill: false })) as Array<
      Record<string, unknown>
    >
    expect(row.mobile).toBe('')
    expect(row.idCard).toBeNull()
    expect(row.name).toBe('张三')
  })

  it('数组字段按复数名称自动填充', () => {
    const [row] = JSON.parse(generateFromTemplate('{"phones":[""],"bankCards":[null]}', { count: 1 })) as Array<
      Record<string, string[]>
    >
    expect(validatePhone(row.phones[0]).ok).toBe(true)
    expect(validateBankCard(row.bankCards[0]).ok).toBe(true)
  })

  it('扩展占位符格式正确', () => {
    const [row] = JSON.parse(
      generateFromTemplate(
        `{
          "qq": "{{qq}}",
          "postcode": "{{postcode}}",
          "mac": "{{mac}}",
          "url": "{{url}}",
          "color": "{{color}}",
          "password": "{{password:16}}",
          "token": "{{token}}",
          "lat": {{lat}},
          "lng": {{lng}}
        }`,
        { count: 1 },
      ),
    ) as Array<Record<string, unknown>>
    expect(String(row.qq)).toMatch(/^[1-9]\d{4,10}$/)
    expect(String(row.postcode)).toMatch(/^[1-8]\d{5}$/)
    expect(String(row.mac)).toMatch(/^02(:[0-9A-F]{2}){5}$/)
    expect(String(row.url)).toMatch(/^https:\/\//)
    expect(String(row.color)).toMatch(/^#[0-9A-F]{6}$/)
    expect(String(row.password)).toHaveLength(16)
    expect(String(row.token)).toMatch(/^[0-9a-f]{32}$/)
    expect(Number(row.lat)).toBeGreaterThanOrEqual(-90)
    expect(Number(row.lat)).toBeLessThanOrEqual(90)
    expect(Number(row.lng)).toBeGreaterThanOrEqual(-180)
    expect(Number(row.lng)).toBeLessThanOrEqual(180)
  })
})
