/* 数据工厂：按 JSON 模板生成测试数据（固定字段保持原样，占位符随机生成） */

import { uuidV4 } from './calc'
import {
  genAddress,
  genBankCard,
  genCity,
  genCompany,
  genEmail,
  genIdCard,
  genIp,
  genName,
  genPhone,
  genProvince,
  genRegion,
  genUscc,
} from './datagen'

export type FactoryFormat = 'json' | 'jsonl' | 'csv'

export interface FactoryPreset {
  id: string
  name: string
  hint: string
  template: string
  count?: number
}

export const DATA_FACTORY_PRESETS: FactoryPreset[] = [
  {
    id: 'user',
    name: '用户资料',
    hint: '姓名 / 手机号 / 身份证 / 银行卡 / 地址等组合',
    count: 5,
    template: `{
  "userId": "{{uuid}}",
  "name": "{{name}}",
  "phone": "{{phone}}",
  "idCard": "{{idcard}}",
  "bankCard": "{{bankcard}}",
  "email": "{{email}}",
  "province": "{{province}}",
  "city": "{{city}}",
  "address": "{{address}}",
  "age": "{{int:18,65}}",
  "vip": "{{bool}}"
}`,
  },
  {
    id: 'order',
    name: '订单（固定字段）',
    hint: 'tenantId / channel / status 不变，其余随机',
    count: 3,
    template: `{
  "tenantId": 1001,
  "channel": "APP",
  "status": "PAID",
  "orderNo": "ORD{{int:10000000,99999999}}",
  "userId": "{{uuid}}",
  "amount": "{{float:9.9,9999,2}}",
  "phone": "{{phone}}",
  "createdAt": "{{datetime:2026-01-01 00:00:00,2026-12-31 23:59:59}}"
}`,
  },
  {
    id: 'auto-fields',
    name: '按字段名自动生成',
    hint: '空字段按名称自动识别：mobile / idCard / bankCard 等',
    count: 3,
    template: `{
  "tenantId": 1001,
  "mobile": "",
  "idCard": "",
  "bankCard": "",
  "name": "",
  "email": "",
  "remark": "固定字段保持不变"
}`,
  },
  {
    id: 'phones',
    name: '批量手机号',
    hint: '一行一个手机号，数量即生成条数',
    count: 10,
    template: `"{{phone}}"`,
  },
  {
    id: 'idcards',
    name: '批量身份证',
    hint: '18 位身份证，校验位真实有效',
    count: 10,
    template: `"{{idcard}}"`,
  },
  {
    id: 'bankcards',
    name: '批量银行卡',
    hint: '19 位银行卡，通过 Luhn 校验',
    count: 10,
    template: `"{{bankcard}}"`,
  },
  {
    id: 'list',
    name: '手机号数组',
    hint: '单个字段里一次生成多个手机号',
    count: 2,
    template: `{
  "requestId": "{{uuid}}",
  "phones": "{{phones:5}}",
  "idCards": "{{idcards:2}}"
}`,
  },
  {
    id: 'product',
    name: '商品 / SKU',
    hint: '嵌套对象、数组与枚举取值',
    count: 3,
    template: `{
  "skuId": "SKU-{{int:1000,9999}}",
  "title": "测试商品{{int:1,99}}",
  "category": "{{enum:数码,家电,服饰,食品,图书}}",
  "price": "{{float:9.9,999.9,2}}",
  "stock": "{{int:0,500}}",
  "onSale": "{{bool}}",
  "tags": ["{{enum:新品,热卖,限时,包邮}}"],
  "supplier": {
    "name": "{{company}}",
    "code": "{{uscc}}",
    "contact": "{{phone}}"
  }
}`,
  },
]

export const DATA_FACTORY_TOKENS: Array<{ token: string; desc: string }> = [
  { token: '{{name}}', desc: '中文姓名' },
  { token: '{{phone}}', desc: '11 位手机号' },
  { token: '{{idcard}}', desc: '18 位身份证（校验位有效）' },
  { token: '{{bankcard}}', desc: '19 位银行卡（Luhn 有效）' },
  { token: '{{email}}', desc: '邮箱' },
  { token: '{{address}}', desc: '省市区 + 街道门牌' },
  { token: '{{province}} / {{city}}', desc: '省份 / 城市' },
  { token: '{{company}}', desc: '公司名称' },
  { token: '{{uscc}}', desc: '统一社会信用代码' },
  { token: '{{ip}}', desc: 'IPv4 地址' },
  { token: '{{uuid}}', desc: 'UUID v4' },
  { token: '{{bool}}', desc: 'true / false' },
  { token: '{{int:1,100}}', desc: '区间整数（返回数字）' },
  { token: '{{float:0,999,2}}', desc: '区间小数（返回数字）' },
  { token: '{{string:8}}', desc: '随机字符串，可选字符集 alnum / hex / lower' },
  { token: '{{enum:男,女}}', desc: '从枚举中随机取一个' },
  { token: '{{date:1990-01-01,2005-12-31}}', desc: '随机日期' },
  { token: '{{datetime}}', desc: '随机日期时间' },
  { token: '{{phones:5}}', desc: '数组：一次生成 5 个不重复手机号' },
  { token: '{{idcards:2}} / {{bankcards:3}}', desc: '数组：批量不重复证件 / 卡号' },
  { token: '{{array:phone,5}}', desc: '通用数组写法' },
  { token: '{{qq}} / {{postcode}}', desc: 'QQ 号 / 6 位邮编' },
  { token: '{{mac}} / {{url}} / {{color}}', desc: 'MAC 地址 / 随机链接 / 颜色值' },
  { token: '{{password}} / {{token}}', desc: '随机密码 / 32 位十六进制令牌' },
  { token: '{{lat}} / {{lng}}', desc: '随机经纬度' },
]

/** 字段名自动推断：用户只写空字符串时按字段名补全对应测试数据 */
const FIELD_TOKEN_RULES: Array<{ pattern: RegExp; token: string }> = [
  { pattern: /^(phone|mobile|tel|cell|telephone|contactphone|phoneno|phonenumber|mobileno)\d*$/, token: 'phone' },
  { pattern: /(手机号|手机号码|联系电话|电话|手机)$/, token: 'phone' },
  { pattern: /(phone|mobile|telephone)$/, token: 'phone' },
  { pattern: /^(idcard|idcardno|idcardnumber|idnumber|identitycard|identityno|idno|身份证|身份证号|身份证号码|证件号)$/, token: 'idcard' },
  { pattern: /(身份证|idcard)/, token: 'idcard' },
  { pattern: /^(bankcard|bankcardno|bankcardnumber|bankaccount|bankaccountno|cardno|银行卡|银行卡号|银行账号|卡号)$/, token: 'bankcard' },
  { pattern: /(银行卡|bankcard)/, token: 'bankcard' },
  { pattern: /^(name|realname|fullname|姓名|名字|真实姓名)$/, token: 'name' },
  { pattern: /^(username|account|loginname|账号|用户名)$/, token: 'string:8,lower' },
  { pattern: /^(email|mail|邮箱|电子邮箱)$/, token: 'email' },
  { pattern: /(email|邮箱)/, token: 'email' },
  { pattern: /(address|addr|地址|住址)/, token: 'address' },
  { pattern: /^(province|省份|省)$/, token: 'province' },
  { pattern: /^(city|城市|市)$/, token: 'city' },
  { pattern: /(company|corp|companyname|公司|企业名称)/, token: 'company' },
  { pattern: /(uscc|creditcode|统一社会信用代码|信用代码)/, token: 'uscc' },
  { pattern: /^(ip|ipaddress|ip地址)$/, token: 'ip' },
  { pattern: /^(uuid|guid)$/, token: 'uuid' },
  { pattern: /^(age|年龄)$/, token: 'int:18,65' },
  { pattern: /^(birthday|birth|dob|birthdate|出生日期|生日)$/, token: 'date:1960-01-01,2005-12-31' },
  { pattern: /(price|amount|money|fee|salary|金额|价格|费用|余额)/, token: 'float:1,9999,2' },
  { pattern: /^(count|quantity|qty|stock|num|数量|库存)$/, token: 'int:0,500' },
  { pattern: /^(url|website|homepage|link|网址|链接)$/, token: 'url' },
  { pattern: /^(qq|qqnumber|qq号)$/, token: 'qq' },
  { pattern: /^(postcode|zipcode|postalcode|邮编|邮政编码)$/, token: 'postcode' },
  { pattern: /^(mac|macaddress|mac地址)$/, token: 'mac' },
]

const SINGLE_PLACEHOLDER = /^\{\{\s*([^{}]+?)\s*\}\}$/
const PLACEHOLDER_GLOBAL = /\{\{\s*([^{}]+?)\s*\}\}/g

function randomUint32(): number {
  const bytes = new Uint8Array(4)
  crypto.getRandomValues(bytes)
  return ((bytes[0] << 24) | (bytes[1] << 16) | (bytes[2] << 8) | bytes[3]) >>> 0
}

function randomInt(min: number, max: number): number {
  const low = Math.ceil(Math.min(min, max))
  const high = Math.floor(Math.max(min, max))
  if (!Number.isFinite(low) || !Number.isFinite(high)) throw new Error('区间参数需要是数字')
  return low + (randomUint32() % (high - low + 1))
}

function randomFloat(min: number, max: number, digits: number): number {
  const low = Math.min(min, max)
  const high = Math.max(min, max)
  const fraction = randomUint32() / 0xffffffff
  const value = low + (high - low) * fraction
  const places = Math.min(6, Math.max(0, Math.floor(digits)))
  return Number(value.toFixed(places))
}

const CHARSETS: Record<string, string> = {
  alnum: 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789',
  alpha: 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz',
  lower: 'abcdefghijklmnopqrstuvwxyz',
  upper: 'ABCDEFGHIJKLMNOPQRSTUVWXYZ',
  number: '0123456789',
  hex: '0123456789abcdef',
}

function randomString(length: number, charset = 'alnum'): string {
  const pool = CHARSETS[charset] ?? CHARSETS.alnum
  const size = Math.min(256, Math.max(1, Math.floor(length)))
  return Array.from({ length: size }, () => pool[randomUint32() % pool.length]).join('')
}

function parseDateLike(text: string): Date {
  const match = /^(\d{4})-(\d{2})-(\d{2})(?:[ T](\d{2}):(\d{2})(?::(\d{2}))?)?$/.exec(text.trim())
  if (!match) throw new Error(`日期格式应为 YYYY-MM-DD 或 YYYY-MM-DD HH:mm:ss：${text}`)
  const date = new Date(
    Number(match[1]),
    Number(match[2]) - 1,
    Number(match[3]),
    Number(match[4] ?? 0),
    Number(match[5] ?? 0),
    Number(match[6] ?? 0),
  )
  if (Number.isNaN(date.getTime())) throw new Error(`无法识别的日期：${text}`)
  return date
}

const pad2 = (value: number) => String(value).padStart(2, '0')

function formatDate(date: Date, withTime: boolean): string {
  const day = `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`
  if (!withTime) return day
  return `${day} ${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}`
}

function randomDate(args: string[], withTime: boolean): string {
  const now = new Date()
  const defaultEnd = formatDate(now, withTime)
  const defaultStart = withTime ? '2024-01-01 00:00:00' : '1980-01-01'
  const start = parseDateLike(args[0]?.trim() || defaultStart)
  const end = parseDateLike(args[1]?.trim() || defaultEnd)
  const low = Math.min(start.getTime(), end.getTime())
  const high = Math.max(start.getTime(), end.getTime())
  const timestamp = low + (randomUint32() % Math.max(1, Math.floor((high - low) / 1000) + 1)) * 1000
  return formatDate(new Date(timestamp), withTime)
}

function uniqueValues(count: number, make: () => string): string[] {
  const total = Math.min(500, Math.max(1, Math.floor(count)))
  const seen = new Set<string>()
  const list: string[] = []
  let guard = 0
  while (list.length < total && guard < total * 30) {
    const value = make()
    if (!seen.has(value)) {
      seen.add(value)
      list.push(value)
    }
    guard += 1
  }
  while (list.length < total) list.push(make())
  return list
}

function clampCount(value: number): number {
  if (!Number.isFinite(value)) return 1
  return Math.min(500, Math.max(1, Math.floor(value)))
}

/** 解析 `name:arg1,arg2` 形式的占位符内容 */
function resolveToken(raw: string): unknown {
  const text = raw.trim()
  if (!text) throw new Error('占位符内容为空')
  const colon = text.indexOf(':')
  const name = (colon >= 0 ? text.slice(0, colon) : text).trim().toLowerCase()
  const rest = colon >= 0 ? text.slice(colon + 1) : ''
  const args = rest ? rest.split(',').map((item) => item.trim()) : []

  switch (name) {
    case 'name':
    case '姓名':
      return genName()
    case 'phone':
    case 'mobile':
    case '手机号':
      return genPhone()
    case 'idcard':
    case 'idcardno':
    case '身份证':
      return genIdCard()
    case 'bankcard':
    case '银行卡':
      return genBankCard()
    case 'email':
    case '邮箱':
      return genEmail()
    case 'address':
    case '地址':
      return genAddress()
    case 'province':
    case '省':
      return genProvince()
    case 'city':
    case '城市':
      return genCity()
    case 'region':
      return genRegion()
    case 'company':
    case '公司':
      return genCompany()
    case 'uscc':
      return genUscc()
    case 'ip':
      return genIp()
    case 'uuid':
      return uuidV4()
    case 'bool':
    case 'boolean':
      return randomUint32() % 2 === 0
    case 'int':
    case 'integer': {
      if (args[0] === undefined || args[0] === '') return randomInt(0, 100)
      const first = Number(args[0])
      if (args[1] === undefined || args[1] === '') return randomInt(0, first)
      return randomInt(first, Number(args[1]))
    }
    case 'float':
    case 'number': {
      let min = 0
      let max = 100
      if (args[0] !== undefined && args[0] !== '') {
        if (args[1] === undefined || args[1] === '') {
          max = Number(args[0])
        } else {
          min = Number(args[0])
          max = Number(args[1])
        }
      }
      if (!Number.isFinite(min) || !Number.isFinite(max)) {
        throw new Error('{{float}} 区间参数需要是数字，例如 {{float:0,999,2}}')
      }
      const digits = args[2] === undefined || args[2] === '' ? 2 : Number(args[2])
      return randomFloat(min, max, Number.isFinite(digits) ? digits : 2)
    }
    case 'string':
    case 'str': {
      const length = args[0] ? Number(args[0]) : 8
      return randomString(Number.isFinite(length) ? length : 8, args[1] || 'alnum')
    }
    case 'enum': {
      if (!args.length) throw new Error('{{enum}} 需要至少提供一个候选值，例如 {{enum:男,女}}')
      return args[randomUint32() % args.length]
    }
    case 'date':
      return randomDate(args, false)
    case 'datetime':
      return randomDate(args, true)
    case 'timestamp':
      return Math.floor(Date.now() / 1000)
    case 'ms':
      return Date.now()
    case 'qq': {
      const first = String(1 + (randomUint32() % 9))
      const length = 5 + (randomUint32() % 7)
      let rest = ''
      for (let index = 1; index < length; index += 1) rest += String(randomUint32() % 10)
      return first + rest
    }
    case 'postcode': {
      const first = String(1 + (randomUint32() % 8))
      let rest = ''
      for (let index = 0; index < 5; index += 1) rest += String(randomUint32() % 10)
      return first + rest
    }
    case 'mac': {
      const bytes = [0x02]
      for (let index = 0; index < 5; index += 1) bytes.push(randomUint32() % 256)
      return bytes.map((value) => value.toString(16).padStart(2, '0').toUpperCase()).join(':')
    }
    case 'url': {
      const domains = ['api.example.com', 'demo.example.cn', 'test.local', 'www.example.org']
      const paths = ['users', 'orders', 'products', 'login', 'v1/profile', 'health']
      return `https://${domains[randomUint32() % domains.length]}/${paths[randomUint32() % paths.length]}`
    }
    case 'color':
      return `#${Array.from({ length: 3 }, () => (randomUint32() % 256).toString(16).padStart(2, '0')).join('').toUpperCase()}`
    case 'password': {
      const length = args[0] ? Number(args[0]) : 12
      const size = Math.min(64, Math.max(6, Number.isFinite(length) ? Math.floor(length) : 12))
      const pool = `${CHARSETS.alnum}@#$%&*!`
      let value = ''
      for (let index = 0; index < size; index += 1) value += pool[randomUint32() % pool.length]
      return value
    }
    case 'token':
      return randomString(args[0] ? Number(args[0]) : 32, 'hex')
    case 'lat':
      return Number((-90 + (randomUint32() / 0xffffffff) * 180).toFixed(4))
    case 'lng':
      return Number((-180 + (randomUint32() / 0xffffffff) * 360).toFixed(4))
    case 'phones':
    case 'idcards':
    case 'bankcards':
    case 'names':
    case 'emails': {
      const count = args[0] ? Number(args[0]) : 5
      const size = clampCount(Number.isFinite(count) ? count : 5)
      if (name === 'phones') return uniqueValues(size, genPhone)
      if (name === 'idcards') return uniqueValues(size, genIdCard)
      if (name === 'bankcards') return uniqueValues(size, genBankCard)
      if (name === 'names') return uniqueValues(size, genName)
      return uniqueValues(size, () => genEmail())
    }
    case 'array': {
      const itemType = args[0]?.trim()
      if (!itemType) throw new Error('{{array:type,count}} 需要指定元素类型，例如 {{array:phone,5}}')
      const count = args[1] ? Number(args[1]) : 5
      const size = clampCount(Number.isFinite(count) ? count : 5)
      if (itemType === 'phone') return uniqueValues(size, genPhone)
      if (itemType === 'idcard') return uniqueValues(size, genIdCard)
      if (itemType === 'bankcard') return uniqueValues(size, genBankCard)
      return Array.from({ length: size }, () => resolveToken(itemType))
    }
    default:
      throw new Error(
        `未知占位符 {{${name}}}；可用：name、phone、idcard、bankcard、email、address、province、city、company、uscc、ip、uuid、bool、int、float、string、enum、date、datetime、qq、postcode、mac、url、color、password、token、lat、lng、phones、idcards、bankcards、array`,
      )
  }
}

function stringifyInline(value: unknown): string {
  if (typeof value === 'string') return value
  if (value === null || value === undefined) return ''
  if (typeof value === 'object') return JSON.stringify(value)
  return String(value)
}

function inferFromFieldName(key: string | undefined): string | null {
  if (!key) return null
  const trimmed = key.trim()
  if (!trimmed) return null
  const normalized = trimmed.replace(/[\s_-]/g, '').toLowerCase()
  const singular = normalized.replace(/(phones|mobiles|idcards|bankcards|emails|addresses)$/, (matched) => {
    if (matched === 'addresses') return 'address'
    return matched.replace(/s$/, '')
  })
  for (const candidate of [normalized, singular]) {
    for (const rule of FIELD_TOKEN_RULES) {
      if (rule.pattern.test(candidate) || rule.pattern.test(trimmed)) return rule.token
    }
  }
  return null
}

function resolveValue(node: unknown, fieldKey?: string, autoFill = true): unknown {
  if (typeof node === 'string') {
    const single = SINGLE_PLACEHOLDER.exec(node.trim())
    if (single) return resolveToken(single[1])
    if (autoFill && !node.trim()) {
      const token = inferFromFieldName(fieldKey)
      if (token) return resolveToken(token)
      return node
    }
    if (!node.includes('{{')) return node
    return node.replace(PLACEHOLDER_GLOBAL, (_match, token: string) => stringifyInline(resolveToken(token)))
  }
  if (node === null && autoFill) {
    const token = inferFromFieldName(fieldKey)
    if (token) return resolveToken(token)
    return node
  }
  if (Array.isArray(node)) return node.map((item) => resolveValue(item, fieldKey, autoFill))
  if (node !== null && typeof node === 'object') {
    const result: Record<string, unknown> = {}
    Object.entries(node as Record<string, unknown>).forEach(([key, value]) => {
      result[key] = resolveValue(value, key, autoFill)
    })
    return result
  }
  return node
}

/**
 * 把 JSON 字符串外直接写的占位符包上引号：
 * `{"phone": {{phone}}}` → `{"phone": "{{phone}}"}`，避免用户必须记得加引号。
 */
function quoteBarePlaceholders(text: string): string {
  let out = ''
  let inString = false
  let escaped = false
  for (let index = 0; index < text.length; index += 1) {
    const char = text[index]
    if (inString) {
      out += char
      if (escaped) escaped = false
      else if (char === '\\') escaped = true
      else if (char === '"') inString = false
      continue
    }
    if (char === '"') {
      inString = true
      out += char
      continue
    }
    if (char === '{' && text[index + 1] === '{') {
      const end = text.indexOf('}}', index + 2)
      if (end > 0) {
        out += `"${text.slice(index, end + 2)}"`
        index = end + 1
        continue
      }
    }
    out += char
  }
  return out
}

function recordsToCsv(records: unknown[]): string {
  if (!records.length) return ''
  const rows = records.map((item) =>
    item !== null && typeof item === 'object' && !Array.isArray(item)
      ? (item as Record<string, unknown>)
      : { value: item },
  )
  const columns: string[] = []
  rows.forEach((row) => {
    Object.keys(row).forEach((key) => {
      if (!columns.includes(key)) columns.push(key)
    })
  })
  const escape = (value: unknown) => {
    const text =
      value === null || value === undefined
        ? ''
        : typeof value === 'object'
          ? JSON.stringify(value)
          : String(value)
    return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text
  }
  return [
    columns.map(escape).join(','),
    ...rows.map((row) => columns.map((column) => escape(row[column])).join(',')),
  ].join('\n')
}

export interface FactoryOptions {
  count?: number
  format?: FactoryFormat
  /** 空字符串 / null 字段按字段名自动生成（mobile → 手机号 等），默认开启 */
  autoFill?: boolean
}

export function generateFromTemplate(templateText: string, options: FactoryOptions = {}): string {
  const raw = templateText.trim()
  if (!raw) throw new Error('请输入 JSON 模板，例如 { "phone": "{{phone}}" }')
  let template: unknown
  try {
    template = JSON.parse(quoteBarePlaceholders(raw))
  } catch (error) {
    throw new Error(`模板解析失败：${error instanceof Error ? error.message : String(error)}`)
  }
  const count = clampCount(Number(options.count ?? 1))
  const format = options.format ?? 'json'
  const autoFill = options.autoFill !== false
  const records = Array.from({ length: count }, () => resolveValue(template, undefined, autoFill))

  if (format === 'jsonl') return records.map((item) => JSON.stringify(item)).join('\n')
  if (format === 'csv') return recordsToCsv(records)
  return JSON.stringify(records, null, 2)
}
