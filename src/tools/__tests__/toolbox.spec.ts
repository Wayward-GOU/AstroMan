import { describe, expect, it } from 'vitest'
import { queryJsonPath, jsonPathHits } from '../jsonpath'
import { jsonDiff } from '../jsondiff'
import { inferJsonSchema } from '../schema'
import { ascii85Decode, ascii85Encode, base58Decode, base58Encode, quotedPrintableDecode, quotedPrintableEncode } from '../encoding'
import { maskText } from '../mask'
import { generateData, validateBankCard, validateIdCard, validatePhone, validateUscc } from '../datagen'
import { baseConvert, colorInfo, dateCalc } from '../calc'
import { jsonToEntity } from '../entity'
import { csvToJson, jsonToCsv, jsonToXml, jsonToYaml, queryToJson, yamlToJson } from '../converters'
import { subnetInfo } from '../network'
import { runRegex } from '../crypto'
import { rc4, rc4Decode, replaceText, rmbUpper } from '../transforms'
import { decodeUlid, generateNanoId, generateUlid } from '../idgen'
import { parseHttpMessage, parseUserAgent } from '../netparse'
import { totp } from '../otp'
import { verifyJwt } from '../jwtverify'
import { searchTools, TOOL_CATEGORIES, TOOLS, TOOL_MAP } from '../registry'
import { timestampInfo } from '../calc'
import { formatCode, formatMarkup, formatSql } from '../formatters'
import { tableToMarkdown } from '../textbox'
import { curlToCode, parseCurl } from '../curlcode'
import { chmodInfo, parseChmod } from '../chmod'
import { renderMarkdown } from '@/utils/markdown'
import { evalExpression, parseMybatisLog, renderMybatis } from '@/utils/mybatis'

const SAMPLE = `{
  "code": 0,
  "data": {
    "list": [
      { "id": 1, "name": "张三" },
      { "id": 2, "name": "李四" }
    ]
  }
}`

describe('工具注册表', () => {
  it('id 唯一且都有渲染形态', () => {
    const ids = TOOLS.map((tool) => tool.id)
    expect(new Set(ids).size).toBe(ids.length)
    TOOLS.forEach((tool) => expect(Boolean(tool.simple) || Boolean(tool.component)).toBe(true))
  })

  it('分类合法且工具总数符合预期', () => {
    const categoryIds = new Set(TOOL_CATEGORIES.map((item) => item.id))
    TOOLS.forEach((tool) => expect(categoryIds.has(tool.category)).toBe(true))
    expect(TOOLS.length).toBe(98)
    expect(TOOL_MAP.size).toBe(TOOLS.length)
  })

  it('simple 工具的选项默认值类型与控件一致', () => {
    TOOLS.forEach((tool) => {
      tool.simple?.options?.forEach((option) => {
        if (option.type === 'number') expect(typeof option.default).toBe('number')
        if (option.type === 'switch') expect(typeof option.default).toBe('boolean')
        if (option.type === 'select') {
          expect(option.options?.some((item) => item.value === option.default)).toBe(true)
        }
      })
    })
  })

  it('别名可被搜索命中', () => {
    expect(searchTools('jp').some((tool) => tool.id === 'jsonpath')).toBe(true)
    expect(searchTools('打码').some((tool) => tool.id === 'mask')).toBe(true)
    expect(searchTools('b85').some((tool) => tool.id === 'ascii85')).toBe(true)
    expect(searchTools('ua解析').some((tool) => tool.id === 'ua-parse')).toBe(true)
  })
})

describe('JSONPath 查询', () => {
  it('按路径取值', () => {
    const hits = jsonPathHits(SAMPLE, '$.data.list[0].name')
    expect(hits).toHaveLength(1)
    expect(hits[0].value).toBe('张三')
  })

  it('通配符批量取值', () => {
    const hits = jsonPathHits(SAMPLE, '$.data.list[*].id')
    expect(hits.map((item) => item.value)).toEqual([1, 2])
  })

  it('递归下降', () => {
    const hits = jsonPathHits(SAMPLE, '$..name')
    expect(hits).toHaveLength(2)
  })

  it('无命中时给出可读提示', () => {
    expect(queryJsonPath(SAMPLE, '$.nope')).toContain('没有匹配到内容')
  })
})

describe('JSON 结构化对比', () => {
  it('识别修改、新增与删除', () => {
    const output = jsonDiff('{"a":1,"b":2}\n---\n{"a":9,"c":3}')
    expect(output).toContain('$.a: 1 → 9')
    expect(output).toContain('+ $.c')
    expect(output).toContain('- $.b')
  })

  it('缺少分隔符时报错', () => {
    expect(() => jsonDiff('{"a":1}')).toThrow('分隔行')
  })

  it('完全一致时直接说明', () => {
    expect(jsonDiff('{"a":[1,2]}\n---\n{"a":[1,2]}')).toContain('完全一致')
  })
})

describe('JSON Schema 推断', () => {
  it('推断对象结构、必填与类型', () => {
    const schema = JSON.parse(inferJsonSchema('{"id":1,"price":9.9,"tags":["a"]}'))
    expect(schema.type).toBe('object')
    expect(schema.properties.id.type).toBe('integer')
    expect(schema.properties.price.type).toBe('number')
    expect(schema.properties.tags.type).toBe('array')
    expect(schema.required).toEqual(['id', 'price', 'tags'])
  })

  it('识别字符串格式', () => {
    const schema = JSON.parse(
      inferJsonSchema('{"mail":"a@b.com","when":"2026-10-30T10:00:00Z","home":"https://x.dev"}'),
    )
    expect(schema.properties.mail.format).toBe('email')
    expect(schema.properties.when.format).toBe('date-time')
    expect(schema.properties.home.format).toBe('uri')
  })

  it('数组合并对象字段', () => {
    const schema = JSON.parse(inferJsonSchema('[{"a":1},{"a":2,"b":"x"}]'))
    expect(Object.keys(schema.properties ?? {})).toEqual([])
    expect(schema.type).toBe('array')
    expect(Object.keys(schema.items.properties)).toEqual(['a', 'b'])
    expect(schema.items.required).toEqual(['a'])
  })
})

describe('编码工具', () => {
  it('Base58 往返', () => {
    const text = 'AstroMan 工具箱'
    expect(base58Decode(base58Encode(text))).toBe(text)
  })

  it('Base58 拒绝非法字符', () => {
    expect(() => base58Decode('0OIl')).toThrow('非法 Base58')
  })

  it('Ascii85 往返并带定界符', () => {
    const text = 'The quick brown fox 你好'
    const encoded = ascii85Encode(text)
    expect(encoded.startsWith('<~')).toBe(true)
    expect(ascii85Decode(encoded)).toBe(text)
  })

  it('Quoted-Printable 往返', () => {
    const text = '你好，AstroMan = 工具'
    expect(quotedPrintableDecode(quotedPrintableEncode(text))).toBe(text)
  })
})

describe('文本脱敏', () => {
  it('自动识别手机号、身份证与邮箱', () => {
    const output = maskText('手机 13800138000，身份证 110101199003071234，邮箱 zhangsan@example.com')
    expect(output).toContain('138****8000')
    expect(output).toContain('110101********1234')
    expect(output).toContain('z***@example.com')
  })

  it('指定规则时只处理该规则', () => {
    const output = maskText('13800138000 / 110101199003071234', 'phone')
    expect(output).toContain('138****8000')
    expect(output).toContain('110101199003071234')
  })

  it('没有可脱敏内容时原样返回', () => {
    expect(maskText('hello world')).toContain('未识别到需要脱敏的内容')
  })
})

describe('造数与证件校验', () => {
  it('生成的身份证校验位正确', () => {
    const rows = JSON.parse(generateData('idcard', 8, 'json')) as { value: string }[]
    rows.forEach((row) => expect(validateIdCard(row.value).ok).toBe(true))
  })

  it('生成的银行卡通过 Luhn 校验', () => {
    const rows = JSON.parse(generateData('bankcard', 8, 'json')) as { value: string }[]
    rows.forEach((row) => expect(validateBankCard(row.value).ok).toBe(true))
  })

  it('生成的统一社会信用代码校验位正确', () => {
    const rows = JSON.parse(generateData('uscc', 8, 'json')) as { value: string }[]
    rows.forEach((row) => expect(validateUscc(row.value).ok).toBe(true))
  })

  it('生成的手机号格式合法', () => {
    const rows = JSON.parse(generateData('phone', 8, 'json')) as { value: string }[]
    rows.forEach((row) => expect(validatePhone(row.value).ok).toBe(true))
  })

  it('错误的身份证校验位会被拒绝', () => {
    expect(validateIdCard('110101199003071235').ok).toBe(false)
  })

  it('CSV 与 SQL 输出结构正确', () => {
    expect(generateData('name', 2, 'csv').split('\n')).toHaveLength(3)
    expect(generateData('name', 2, 'sql')).toContain('INSERT INTO t_test_data')
  })
})

describe('工具正确性回归', () => {
  it('RC4 加密后可以还原中文与多字节字符', () => {
    const plain = 'AstroMan 工具箱 · 测试 123'
    expect(rc4Decode(rc4(plain, 'secret-key'), 'secret-key')).toBe(plain)
  })

  it('人民币大写金额处理零与小数', () => {
    expect(rmbUpper('1234567.89')).toBe('壹佰贰拾叁万肆仟伍佰陆拾柒元捌角玖分')
    expect(rmbUpper('100000001')).toBe('壹亿零壹元整')
    expect(rmbUpper('1001')).toBe('壹仟零壹元整')
    expect(rmbUpper('1010')).toBe('壹仟零壹拾元整')
    expect(rmbUpper('0.5')).toBe('伍角整')
    expect(rmbUpper('0.05')).toBe('伍分')
    expect(rmbUpper('0.55')).toBe('伍角伍分')
    expect(rmbUpper('-12.3')).toBe('负壹拾贰元叁角整')
  })

  it('普通文本替换不解析替换串里的 $ 模式', () => {
    expect(replaceText('abc', 'b', '$&$&', {})).toBe('a$&$&c')
    expect(replaceText('a1b2', '\\d', '#', { regex: true })).toBe('a#b#')
  })

  it('进制转换正确输出负数并按源进制裁剪前缀', () => {
    expect(baseConvert('-10', 10)[2]).toBe('-1010')
    expect(baseConvert('-10', 10)[16]).toBe('-A')
    expect(baseConvert('0x10', 16)[10]).toBe('16')
    expect(baseConvert('0x', 36)[10]).toBe('33')
  })

  it('颜色 HSV 色相与 HSV / CMYK 回读正确', () => {
    expect(colorInfo('rgb(255, 0, 0)').hsv).toBe('hsv(0, 100%, 100%)')
    expect(colorInfo('rgb(0, 255, 0)').hsv).toBe('hsv(120, 100%, 100%)')
    expect(colorInfo('hsv(120, 100%, 100%)').hex).toBe('#00FF00')
    expect(colorInfo('cmyk(0%, 100%, 100%, 0%)').hex).toBe('#FF0000')
  })

  it('日期加减缺少天数时报错而不是静默加 0 天', () => {
    expect(() => dateCalc('2024-01-01', 'add')).toThrow('天数')
    expect(dateCalc('2024-01-01 12:00:00 2', 'add')).toContain('2024-01-03')
  })

  it('实体生成保留原始 JSON 字段名且类名不重复', () => {
    const go = jsonToEntity('go', '{"user_name":"a","created_at":"x"}', {})
    expect(go).toContain('json:"user_name"')
    expect(go).toContain('json:"created_at"')
    const java = jsonToEntity('java', '[{"id":1}]', {})
    expect(java.match(/public class Root\b/g)?.length).toBe(1)
    expect(java).toContain('public class RootItem')
    const csharp = jsonToEntity('csharp', '[{"id":1}]', {})
    expect(csharp).toContain('using System.Collections.Generic;')
  })

  it('JSON 转 XML 保留对象属性', () => {
    const xml = jsonToXml('{"user":{"@id":"1","name":"张三"}}', 'root')
    expect(xml).toContain('<user id="1">')
    expect(xml).toContain('<name>张三</name>')
    expect(xml).toContain('</user>')
  })

  it('JSON 转 YAML 给数字样式字符串加引号', () => {
    const yaml = jsonToYaml('{"id":"123","code":"007","date":"2024-01-01"}')
    expect(yaml).toContain("id: '123'")
    expect(yaml).toContain("code: '007'")
    expect(yaml).toContain("date: '2024-01-01'")
  })

  it('QueryString 解析不受原型链字段影响', () => {
    const parsed = JSON.parse(queryToJson('toString=1&__proto__=x')) as Record<string, unknown>
    expect(parsed.toString).toBe('1')
    expect(parsed.__proto__).toBe('x')
    expect(Array.isArray(parsed.toString)).toBe(false)
  })

  it('JSONPath 不读取原型链属性', () => {
    expect(jsonPathHits('{"a":1}', '$.toString')).toHaveLength(0)
  })

  it('子网 /31 可用数为 2 且按实际 IP 判断地址属性', () => {
    expect(subnetInfo('192.168.1.10/31').hostCount).toBe(2)
    expect(subnetInfo('172.16.5.5/8').scope).toContain('私有地址')
    expect(subnetInfo('127.0.0.1/8').scope).toContain('回环')
  })

  it('正则可关闭 g 只取第一处匹配', () => {
    expect(runRegex('a', 'g', 'aaa').matches).toHaveLength(3)
    expect(runRegex('a', '', 'aaa').matches).toHaveLength(1)
    expect(runRegex('a', 'i', 'A').matches).toHaveLength(1)
  })
})

describe('ID 生成', () => {
  it('ULID 长度 26 且可还原时间', () => {
    const ulid = generateUlid(1700000000000)
    expect(ulid).toHaveLength(26)
    expect(ulid).toMatch(/^[0-9A-HJKMNP-TV-Z]{26}$/)
    expect(decodeUlid(ulid)).toBe(1700000000000)
  })

  it('NanoID 按指定长度生成且字符集安全', () => {
    const id = generateNanoId(32)
    expect(id).toHaveLength(32)
    expect(id).toMatch(/^[A-Za-z0-9_-]+$/)
  })
})

describe('网络文本解析', () => {
  it('识别 Edge 与 Windows', () => {
    const ua =
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 Edg/126.0.0.0'
    const output = parseUserAgent(ua)
    expect(output).toContain('Edge')
    expect(output).toContain('Windows 11 / 10')
  })

  it('识别微信内置浏览器与 Android', () => {
    const ua =
      'Mozilla/5.0 (Linux; Android 13; PGT-AN10) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/111.0 Mobile Safari/537.36 MicroMessenger/8.0.42'
    const output = parseUserAgent(ua)
    expect(output).toContain('微信内置浏览器 8.0.42')
    expect(output).toContain('Android 手机')
  })

  it('解析原始请求行、查询参数与请求头', () => {
    const raw = 'GET /api/users?page=2&size=20 HTTP/1.1\nHost: api.example.com\nAccept: */*\n\n'
    const parsed = parseHttpMessage(raw)
    expect(parsed.kind).toBe('request')
    expect(parsed.method).toBe('GET')
    expect(parsed.url).toBe('/api/users?page=2&size=20')
    expect(parsed.headers).toHaveLength(2)
  })

  it('解析状态行', () => {
    const parsed = parseHttpMessage('HTTP/1.1 404 Not Found\nContent-Type: application/json\n\n{"msg":"x"}')
    expect(parsed.kind).toBe('response')
    expect(parsed.status).toBe('404 Not Found')
  })
})

describe('TOTP', () => {
  it('通过 RFC 6238 SHA-1 测试向量（T=59）', async () => {
    const secret = 'GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ'
    const result = await totp(secret, { digits: 8, timestamp: 59000 })
    expect(result.code).toBe('94287082')
  })

  it('剩余秒数在周期范围内', async () => {
    const result = await totp('JBSWY3DPEHPK3PXP', { period: 30, timestamp: 61000 })
    expect(result.remaining).toBeGreaterThan(0)
    expect(result.remaining).toBeLessThanOrEqual(30)
  })
})

describe('JWT 验签', () => {
  async function signHs256(payload: Record<string, unknown>, secret: string): Promise<string> {
    const encoder = new TextEncoder()
    const part = (value: string) => Buffer.from(value).toString('base64url')
    const header = part(JSON.stringify({ alg: 'HS256', typ: 'JWT' }))
    const body = part(JSON.stringify(payload))
    const key = await crypto.subtle.importKey('raw', encoder.encode(secret), { name: 'HMAC', hash: 'SHA-256' }, false, [
      'sign',
    ])
    const signature = new Uint8Array(await crypto.subtle.sign('HMAC', key, encoder.encode(`${header}.${body}`)))
    return `${header}.${body}.${Buffer.from(signature).toString('base64url')}`
  }

  it('HS256 签名通过校验', async () => {
    const token = await signHs256({ sub: '1001', exp: Math.floor(Date.now() / 1000) + 600 }, 'secret-key')
    const output = await verifyJwt(token, 'secret-key')
    expect(output).toContain('通过')
    expect(output).toContain('有效')
  })

  it('篡改后签名不通过', async () => {
    const token = await signHs256({ sub: '1001' }, 'secret-key')
    const parts = token.split('.')
    const tampered = `${parts[0]}.${Buffer.from('{"sub":"9999"}').toString('base64url')}.${parts[2]}`
    const output = await verifyJwt(tampered, 'secret-key')
    expect(output).toContain('未通过')
  })

  it('过期令牌给出过期状态', async () => {
    const token = await signHs256({ exp: Math.floor(Date.now() / 1000) - 3600 }, 'k')
    const output = await verifyJwt(token, 'k')
    expect(output).toContain('已过期')
  })
})

describe('转换器与格式化回归', () => {
  it('JSON 转 XML 支持属性与 #text 混排', () => {
    const xml = jsonToXml('{"user":{"@id":"1","#text":"张三"}}', 'root')
    expect(xml).toContain('<user id="1">张三</user>')
    const nested = jsonToXml('{"user":{"@id":"1","#text":"备注","name":"张三"}}', 'root')
    expect(nested).toContain('<user id="1">')
    expect(nested).toContain('  备注')
    expect(nested).toContain('  <name>张三</name>')
  })

  it('YAML 对关键字 / 数字键加引号并支持顶层标量', () => {
    const yaml = jsonToYaml('{"true":"x","123":"y"}')
    expect(yaml).toContain("'true': x")
    expect(yaml).toContain("'123': y")
    expect(yamlToJson('hello')).toBe('"hello"')
    expect(yamlToJson('42')).toBe('42')
    expect(JSON.parse(yamlToJson("'true': x\nok: 1"))).toEqual({ true: 'x', ok: 1 })
  })

  it('CSV 支持自定义分隔符转义与 BOM 清理', () => {
    expect(jsonToCsv('[{"name":"a;b","note":"x"}]', ';')).toContain('"a;b";x')
    const rows = JSON.parse(csvToJson('\uFEFFname;note\n"a;b";x', ';')) as Array<Record<string, string>>
    expect(rows[0].name).toBe('a;b')
    expect(rows[0].note).toBe('x')
  })

  it('HTML 格式化保留 pre / script 内原始空白', () => {
    const html = formatMarkup('<div><pre>a\n  b</pre></div>', 'pretty')
    expect(html).toContain('a\n  b')
  })

  it('JS 格式化不会在 for 循环分号处断行', () => {
    const code = formatCode('for (let i = 0; i < 3; i++) {\nsum += i;\n}', 'pretty')
    expect(code).toContain('for (let i = 0; i < 3; i++)')
    expect(code).toContain('sum += i;')
  })

  it('SQL 压缩保留字符串内部空格', () => {
    expect(formatSql("SELECT 'a   b' FROM t WHERE x = 1", 'minify')).toContain("'a   b'")
  })

  it('表格转 Markdown 兼容已有 Markdown 表格输入', () => {
    const md = tableToMarkdown('| a | b |\n| --- | --- |\n| 1 | 2 |')
    expect(md).toBe('| a | b |\n| --- | --- |\n| 1 | 2 |')
  })

  it('实体生成支持 Python / Kotlin / Swift', () => {
    const sample = '{"id":1,"name":"a","tags":["x"],"owner":{"email":"a@b.com"}}'
    const py = jsonToEntity('python', sample, { rootName: 'User' })
    expect(py).toContain('@dataclass')
    expect(py).toContain('class User:')
    expect(py).toContain('Owner')
    const kt = jsonToEntity('kotlin', sample, { rootName: 'User' })
    expect(kt).toContain('data class User(')
    expect(kt).toContain('val tags: List<String>')
    const swift = jsonToEntity('swift', sample, { rootName: 'User' })
    expect(swift).toContain('struct User: Codable')
    expect(swift).toContain('[String]')
  })

  it('时间戳解析支持 ISO 8601 与常用本地时间', () => {
    expect(timestampInfo('2024-03-01T00:00:00Z')).toContain('毫秒时间戳：1709251200000')
    expect(timestampInfo('2024-03-01 12:30:00')).toContain('2024-03-01 12:30:00')
    expect(colorInfo('rgb(100%, 0%, 0%)').hex).toBe('#FF0000')
    expect(colorInfo('rgba(255, 0, 0, 50%)').rgba).toBe('rgba(255, 0, 0, 0.5)')
  })

  it('Markdown 任务列表渲染为只读复选框', () => {
    const html = renderMarkdown('- [ ] 待办\n- [x] 已完成')
    expect(html).toContain('class="md-task-box"')
    expect(html).toContain(' checked')
    expect(html).toContain('task-list-item')
    expect(html).not.toContain('[x]')
  })
})

describe('MyBatis 回归', () => {
  it('表达式支持减法 / 一元正负号', () => {
    expect(evalExpression('a-b', { a: 5, b: 2 })).toBe(3)
    expect(evalExpression('-a', { a: 2 })).toBe(-2)
    expect(evalExpression('+a', { a: '3' })).toBe(3)
  })

  it('set 标签清理首尾逗号', () => {
    const result = renderMybatis(
      '<update id="u">update t <set><if test="name != null">name = #{name},</if></set> where id = #{id}</update>',
      { name: 'n', id: 1 },
      'literal',
      false,
    )
    expect(result.sql).toContain("SET name = 'n'")
    expect(result.sql).not.toContain("'n',")
    expect(result.sql).toContain('where id = 1')
  })

  it('参数替换单次完成，不展开参数值里的占位符', () => {
    const result = renderMybatis(
      '<select id="s">select ${raw} from t</select>',
      { raw: '#{secret}' },
      'literal',
      false,
    )
    expect(result.sql).toContain('#{secret}')
    expect(result.sql).not.toContain('NULL')
  })

  it('日志参数解析保留字符串中的逗号与括号', () => {
    const log = [
      '2024-01-01 12:00:00.123 DEBUG 1 --- [main] c.e.m.UserMapper.select - ==>  Preparing: select * from t where id = ? and name = ? and remark = ?',
      '2024-01-01 12:00:00.124 DEBUG 1 --- [main] c.e.m.UserMapper.select - ==> Parameters: 1(Long), a, b (x)(String), NULL',
      '2024-01-01 12:00:00.125 DEBUG 1 --- [main] c.e.m.UserMapper.select - <==      Total: 1',
    ].join('\n')
    const parsed = parseMybatisLog(log)
    expect(parsed.statements).toHaveLength(1)
    const params = parsed.statements[0].params
    expect(params).toHaveLength(3)
    expect(params[0].literal).toBe('1')
    expect(params[1].literal).toBe("'a, b (x)'")
    expect(params[2].literal).toBe('NULL')
  })
})

describe('cURL 转代码', () => {
  const curl = `curl 'https://api.example.com/v1/users?page=1' \\
  -H 'Accept: application/json' \\
  -H 'Content-Type: application/json' \\
  --data-raw '{"name":"张三","role":"admin"}' \\
  --compressed`

  it('解析请求方法、地址、请求头与 JSON 请求体', () => {
    const parsed = parseCurl(curl)
    expect(parsed.method).toBe('POST')
    expect(parsed.url).toBe('https://api.example.com/v1/users?page=1')
    expect(parsed.headers.find((item) => item.name === 'Accept')?.value).toBe('application/json')
    expect(parsed.body).toBe('{"name":"张三","role":"admin"}')
  })

  it('生成 Fetch / Axios / Python / Go 代码', () => {
    const fetch = curlToCode(curl, 'fetch')
    expect(fetch).toContain('await fetch("https://api.example.com/v1/users?page=1", {')
    expect(fetch).toContain('method: "POST"')
    expect(fetch).toContain('body: JSON.stringify(')
    const axios = curlToCode(curl, 'axios')
    expect(axios).toContain('import axios from "axios"')
    expect(axios).toContain('method: "post"')
    const python = curlToCode(curl, 'python')
    expect(python).toContain('import requests')
    expect(python).toContain('requests.post(')
    expect(python).toContain('json=')
    const go = curlToCode(curl, 'go')
    expect(go).toContain('http.NewRequest("POST"')
    expect(go).toContain('req.Header.Set("Accept"')
  })

  it('支持基础认证、-G 查询参数与表单', () => {
    const parsed = parseCurl("curl -u user:pass -X GET 'https://a.com/path' -d 'a=1&b=2'")
    expect(parsed.headers.find((item) => item.name === 'Authorization')?.value).toMatch(/^Basic /)
    const getForm = parseCurl("curl -G 'https://a.com/search' -d 'q=abc'")
    expect(getForm.url).toBe('https://a.com/search?q=abc')
    expect(getForm.method).toBe('GET')
    const pyForm = curlToCode("curl -F 'name=张三' -F 'file=@a.png' https://a.com/upload", 'python')
    expect(pyForm).toContain('files=')
    expect(pyForm).toContain('open("a.png", "rb")')
    const goForm = curlToCode("curl -F 'name=张三' https://a.com/upload", 'go')
    expect(goForm).toContain('multipart.NewWriter')
  })

  it('非 curl 命令或未闭合引号给出清晰错误', () => {
    expect(() => parseCurl('wget https://a.com')).toThrow('curl')
    expect(() => parseCurl("curl 'https://a.com")).toThrow('未闭合')
  })
})

describe('chmod 权限换算', () => {
  it('八进制与符号权限互转', () => {
    const info = parseChmod('755')
    expect(info.octal).toBe('0755')
    expect(info.shortOctal).toBe('755')
    expect(info.symbolic).toBe('rwxr-xr-x')
    expect(info.lsMode).toBe('-rwxr-xr-x')
    expect(parseChmod('rwxr-xr-x').octal).toBe('0755')
    expect(parseChmod('rwsr-xr-x').octal).toBe('4755')
  })

  it('符号表达式按基础权限计算', () => {
    expect(parseChmod('u+rwx,go+rx', '644').octal).toBe('0755')
    expect(parseChmod('u+x', '644').octal).toBe('0744')
    expect(parseChmod('go-w', '666').octal).toBe('0644')
  })

  it('支持 setuid / setgid / sticky 特殊位', () => {
    const info = parseChmod('4755')
    expect(info.symbolic).toBe('rwsr-xr-x')
    expect(info.special.join('')).toContain('setuid')
    expect(parseChmod('1777').symbolic).toBe('rwxrwxrwt')
    expect(parseChmod('2755').symbolic).toBe('rwxr-sr-x')
    expect(parseChmod('7777').symbolic).toBe('rwsrwsrwt')
  })

  it('多行输入与输出文本', () => {
    const output = chmodInfo('755\nrwxr-xr-x')
    expect(output).toContain('八进制：0755')
    expect(output).toContain('命令：chmod 0755 <文件>')
    expect(output).toContain('所有者 (u)：rwx = 7')
    expect(() => parseChmod('999')).toThrow()
  })
})
