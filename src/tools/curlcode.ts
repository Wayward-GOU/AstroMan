export interface CurlHeader {
  name: string
  value: string
}

export interface CurlRequest {
  method: string
  url: string
  headers: CurlHeader[]
  body?: string
  basicAuth?: { user: string; password: string }
  formFields?: { name: string; value: string; file?: boolean }[]
  compressed: boolean
  ignoreCert: boolean
}

export type CurlTarget = 'fetch' | 'axios' | 'python' | 'go'

/** 解析类 shell 参数，支持单/双引号、$'...'、反斜杠续行 */
export function tokenizeCurl(input: string): string[] {
  const text = input.replace(/\\\r?\n/g, ' ').trim()
  const tokens: string[] = []
  let current = ''
  let hasToken = false
  let i = 0
  while (i < text.length) {
    const ch = text[i]
    if (/\s/.test(ch)) {
      if (hasToken) {
        tokens.push(current)
        current = ''
        hasToken = false
      }
      i += 1
      continue
    }
    hasToken = true
    if (ch === "'") {
      i += 1
      while (i < text.length && text[i] !== "'") {
        current += text[i]
        i += 1
      }
      if (i >= text.length) throw new Error('单引号未闭合')
      i += 1
      continue
    }
    if (ch === '$' && text[i + 1] === "'") {
      i += 2
      while (i < text.length && text[i] !== "'") {
        if (text[i] === '\\') {
          i += 1
          if (i >= text.length) throw new Error('转义序列不完整')
          const esc = text[i]
          const map: Record<string, string> = { n: '\n', r: '\r', t: '\t', "'": "'", '\\': '\\', '"': '"', '0': '\0' }
          if (esc === 'x') {
            const hex = text.slice(i + 1, i + 3)
            if (!/^[0-9a-fA-F]{2}$/.test(hex)) throw new Error('无效的 \\x 转义')
            current += String.fromCharCode(parseInt(hex, 16))
            i += 3
            continue
          }
          if (esc === 'u') {
            const hex = text.slice(i + 1, i + 5)
            if (!/^[0-9a-fA-F]{4}$/.test(hex)) throw new Error('无效的 \\u 转义')
            current += String.fromCharCode(parseInt(hex, 16))
            i += 5
            continue
          }
          current += map[esc] ?? esc
          i += 1
        } else {
          current += text[i]
          i += 1
        }
      }
      if (i >= text.length) throw new Error('$ 字符串引号未闭合')
      i += 1
      continue
    }
    if (ch === '"') {
      i += 1
      while (i < text.length && text[i] !== '"') {
        if (text[i] === '\\' && i + 1 < text.length) {
          const next = text[i + 1]
          if (next === '\n') {
            i += 2
            continue
          }
          if (next === '"' || next === '\\' || next === '$' || next === '`') {
            current += next
            i += 2
            continue
          }
        }
        current += text[i]
        i += 1
      }
      if (i >= text.length) throw new Error('双引号未闭合')
      i += 1
      continue
    }
    if (ch === '\\' && i + 1 < text.length) {
      current += text[i + 1]
      i += 2
      continue
    }
    current += ch
    i += 1
  }
  if (hasToken) tokens.push(current)
  return tokens
}

const VALUE_FLAGS = new Set([
  '-X', '--request', '-H', '--header', '-d', '--data', '--data-raw', '--data-ascii', '--data-binary',
  '--data-urlencode', '-F', '--form', '-u', '--user', '-b', '--cookie', '-A', '--user-agent',
  '-e', '--referer', '--url', '-o', '--output', '-x', '--proxy', '-m', '--max-time',
  '--connect-timeout', '--cacert', '--cert', '--key', '--resolve', '--cookie-jar', '-w',
  '--write-out', '-T', '--upload-file', '--retry', '--interface', '-E',
])

function splitHeader(value: string): CurlHeader {
  const index = value.indexOf(':')
  if (index <= 0) throw new Error(`请求头格式应为 "Name: Value"：${value}`)
  return { name: value.slice(0, index).trim(), value: value.slice(index + 1).trim() }
}

export function parseCurl(input: string): CurlRequest {
  const tokens = tokenizeCurl(input)
  if (!tokens.length || !/^curl$/i.test(tokens[0])) {
    throw new Error('请输入以 curl 开头的命令')
  }
  let method = ''
  let url = ''
  const headers: CurlHeader[] = []
  const dataParts: string[] = []
  const formFields: { name: string; value: string; file?: boolean }[] = []
  let basicAuth: { user: string; password: string } | undefined
  let compressed = false
  let ignoreCert = false
  let asGet = false
  let head = false
  let cookies: string[] = []
  let jsonFlag = false
  let explicitContentType = false
  let index = 1
  while (index < tokens.length) {
    let token = tokens[index]
    if (!token.startsWith('-')) {
      if (!url) url = token
      index += 1
      continue
    }
    let inlineValue: string | undefined
    if (token.startsWith('--') && token.includes('=')) {
      const eq = token.indexOf('=')
      inlineValue = token.slice(eq + 1)
      token = token.slice(0, eq)
    }
    if (token === '--compressed') {
      compressed = true
      index += 1
      continue
    }
    if (token === '-k' || token === '--insecure') {
      ignoreCert = true
      index += 1
      continue
    }
    if (token === '-G' || token === '--get') {
      asGet = true
      index += 1
      continue
    }
    if (token === '-I' || token === '--head') {
      head = true
      index += 1
      continue
    }
    if (token === '--json') {
      jsonFlag = true
      const value = inlineValue ?? tokens[index + 1]
      if (value === undefined) throw new Error('--json 缺少内容')
      dataParts.push(value)
      index += inlineValue !== undefined ? 1 : 2
      continue
    }
    if (token === '-L' || token === '--location' || token === '-s' || token === '--silent' || token === '-S' || token === '--show-error' || token === '-v' || token === '--verbose' || token === '-i' || token === '--include' || token === '--http2' || token === '--http1.1' || token === '-f' || token === '--fail') {
      index += 1
      continue
    }
    if (!VALUE_FLAGS.has(token)) {
      // 未知无值参数，跳过
      if (token.startsWith('--') && tokens[index + 1] && !tokens[index + 1].startsWith('-') && /^--(?:output|proxy|max-time|connect-timeout|cacert|cert|key|resolve|cookie-jar|write-out|upload-file|retry|interface)/.test(token)) {
        index += 2
      } else {
        index += 1
      }
      continue
    }
    const value = inlineValue ?? tokens[index + 1]
    if (value === undefined) throw new Error(`参数 ${token} 缺少取值`)
    index += inlineValue !== undefined ? 1 : 2
    switch (token) {
      case '-X':
      case '--request':
        method = value.toUpperCase()
        break
      case '-H':
      case '--header': {
        const header = splitHeader(value)
        if (header.name.toLowerCase() === 'content-type') explicitContentType = true
        headers.push(header)
        break
      }
      case '-d':
      case '--data':
      case '--data-raw':
      case '--data-ascii':
      case '--data-binary':
        dataParts.push(value)
        break
      case '--data-urlencode': {
        if (/^[^=]+@/.test(value) || value.startsWith('@')) {
          const at = value.lastIndexOf('@')
          dataParts.push(`${encodeURIComponent(value.slice(0, at))}=@${value.slice(at + 1)}`)
        } else {
          const eq = value.indexOf('=')
          if (eq > 0) dataParts.push(`${encodeURIComponent(value.slice(0, eq))}=${encodeURIComponent(value.slice(eq + 1))}`)
          else dataParts.push(encodeURIComponent(value))
        }
        break
      }
      case '-F':
      case '--form': {
        const eq = value.indexOf('=')
        if (eq <= 0) throw new Error(`表单字段格式应为 name=value：${value}`)
        const raw = value.slice(eq + 1)
        formFields.push({ name: value.slice(0, eq), value: raw.replace(/^[<@]/, ''), file: raw.startsWith('@') || raw.startsWith('<') })
        break
      }
      case '-u':
      case '--user': {
        const colon = value.indexOf(':')
        basicAuth = colon >= 0 ? { user: value.slice(0, colon), password: value.slice(colon + 1) } : { user: value, password: '' }
        break
      }
      case '-b':
      case '--cookie':
        cookies.push(value)
        break
      case '-A':
      case '--user-agent':
        headers.push({ name: 'User-Agent', value })
        break
      case '-e':
      case '--referer':
        headers.push({ name: 'Referer', value })
        break
      case '--url':
        url = value
        break
      default:
        break
    }
  }
  if (!url) throw new Error('cURL 命令中缺少 URL')
  if (jsonFlag) {
    if (!explicitContentType) headers.push({ name: 'Content-Type', value: 'application/json' })
    if (!headers.some((item) => item.name.toLowerCase() === 'accept')) headers.push({ name: 'Accept', value: 'application/json' })
  }
  if (cookies.length) {
    const existing = headers.find((item) => item.name.toLowerCase() === 'cookie')
    const merged = cookies.join('; ')
    if (existing) existing.value = `${existing.value}; ${merged}`
    else headers.push({ name: 'Cookie', value: merged })
  }
  if (compressed && !headers.some((item) => item.name.toLowerCase() === 'accept-encoding')) {
    headers.push({ name: 'Accept-Encoding', value: 'gzip, deflate, br' })
  }
  if (basicAuth) {
    const bytes = new TextEncoder().encode(`${basicAuth.user}:${basicAuth.password}`)
    let binary = ''
    bytes.forEach((byte) => {
      binary += String.fromCharCode(byte)
    })
    const token = btoa(binary)
    if (!headers.some((item) => item.name.toLowerCase() === 'authorization')) {
      headers.push({ name: 'Authorization', value: `Basic ${token}` })
    }
  }
  let body: string | undefined
  if (dataParts.length) {
    if (formFields.length) throw new Error('暂不支持同时使用 -d 与 -F')
    body = dataParts.join('&')
  }
  if (asGet && body !== undefined) {
    const sep = url.includes('?') ? '&' : '?'
    url = `${url}${sep}${body}`
    body = undefined
  }
  if (formFields.length) {
    if (!headers.some((item) => item.name.toLowerCase() === 'content-type')) {
      headers.push({ name: 'Content-Type', value: 'multipart/form-data' })
    }
  }
  if (!method) {
    method = head ? 'HEAD' : body !== undefined || formFields.length ? 'POST' : 'GET'
  }
  return {
    method,
    url,
    headers,
    body,
    basicAuth,
    formFields: formFields.length ? formFields : undefined,
    compressed,
    ignoreCert,
  }
}

function prettyJson(value: string): string | null {
  try {
    const parsed = JSON.parse(value)
    return JSON.stringify(parsed, null, 2)
  } catch {
    return null
  }
}

function isJsonBody(request: CurlRequest): boolean {
  if (!request.body) return false
  const contentType = request.headers.find((item) => item.name.toLowerCase() === 'content-type')?.value ?? ''
  if (contentType.includes('json')) return true
  const trimmed = request.body.trim()
  return (trimmed.startsWith('{') && trimmed.endsWith('}')) || (trimmed.startsWith('[') && trimmed.endsWith(']'))
}

function indent(text: string, spaces: number): string {
  const pad = ' '.repeat(spaces)
  return text.split('\n').map((line) => (line ? pad + line : line)).join('\n')
}

function jsHeaders(request: CurlRequest): string {
  const entries = request.headers.map((item) => `    ${JSON.stringify(item.name)}: ${JSON.stringify(item.value)},`)
  return `{\n${entries.join('\n')}\n  }`
}

function fetchCode(request: CurlRequest): string {
  const lines: string[] = []
  if (request.formFields) {
    lines.push('const form = new FormData()')
    for (const field of request.formFields) {
      if (field.file) lines.push(`form.append(${JSON.stringify(field.name)}, fileInput.files[0])`)
      else lines.push(`form.append(${JSON.stringify(field.name)}, ${JSON.stringify(field.value)})`)
    }
  }
  lines.push(`const res = await fetch(${JSON.stringify(request.url)}, {`)
  lines.push(`  method: ${JSON.stringify(request.method)},`)
  const headers = request.headers.filter((item) => !(request.formFields && item.name.toLowerCase() === 'content-type'))
  if (headers.length) {
    lines.push(`  headers: {\n${headers.map((item) => `    ${JSON.stringify(item.name)}: ${JSON.stringify(item.value)},`).join('\n')}\n  },`)
  }
  if (request.formFields) {
    lines.push('  body: form,')
  } else if (request.body !== undefined) {
    if (isJsonBody(request)) {
      const json = prettyJson(request.body)
      if (json !== null) lines.push(`  body: JSON.stringify(${indent(json, 2)}),`)
      else lines.push(`  body: ${JSON.stringify(request.body)},`)
    } else lines.push(`  body: ${JSON.stringify(request.body)},`)
  }
  lines.push('})')
  lines.push('')
  lines.push('if (!res.ok) throw new Error(`HTTP ${res.status}`)')
  lines.push('const data = await res.json()')
  lines.push('console.log(data)')
  return lines.join('\n')
}

function axiosCode(request: CurlRequest): string {
  const lines: string[] = ['import axios from "axios"', '']
  lines.push('const res = await axios({')
  lines.push(`  method: ${JSON.stringify(request.method.toLowerCase())},`)
  lines.push(`  url: ${JSON.stringify(request.url)},`)
  const headers = request.headers.filter((item) => !(request.formFields && item.name.toLowerCase() === 'content-type'))
  if (headers.length) lines.push(`  headers: ${jsHeaders(request)},`)
  if (request.formFields) {
    lines.push('  data: (() => {')
    lines.push('    const form = new FormData()')
    for (const field of request.formFields) {
      if (field.file) lines.push(`    form.append(${JSON.stringify(field.name)}, fileInput.files[0])`)
      else lines.push(`    form.append(${JSON.stringify(field.name)}, ${JSON.stringify(field.value)})`)
    }
    lines.push('    return form')
    lines.push('  })(),')
  } else if (request.body !== undefined) {
    if (isJsonBody(request)) {
      const json = prettyJson(request.body)
      if (json !== null) lines.push(`  data: ${indent(json, 2)},`)
      else lines.push(`  data: ${JSON.stringify(request.body)},`)
    } else lines.push(`  data: ${JSON.stringify(request.body)},`)
  }
  lines.push('})')
  lines.push('console.log(res.data)')
  return lines.join('\n')
}

function pyDict(value: Record<string, string>, spaces = 4): string {
  const entries = Object.entries(value)
  if (!entries.length) return '{}'
  const pad = ' '.repeat(spaces)
  return `{\n${entries.map(([key, item]) => `${pad}${JSON.stringify(key)}: ${JSON.stringify(item)},`).join('\n')}\n}`
}

function pythonCode(request: CurlRequest): string {
  const lines = ['import requests', '']
  const func = request.method.toLowerCase()
  const args: string[] = [JSON.stringify(request.url)]
  const headers = request.headers.filter((item) => !(request.formFields && item.name.toLowerCase() === 'content-type'))
  if (headers.length) args.push(`headers=${indent(pyDict(Object.fromEntries(headers.map((item) => [item.name, item.value]))), 4)}`)
  if (request.formFields) {
    const files = request.formFields.filter((item) => item.file)
    const data = request.formFields.filter((item) => !item.file)
    if (data.length) args.push(`data=${indent(pyDict(Object.fromEntries(data.map((item) => [item.name, item.value]))), 4)}`)
    if (files.length) args.push(`files={${files.map((item) => `${JSON.stringify(item.name)}: open(${JSON.stringify(item.value)}, "rb")`).join(', ')}}`)
  } else if (request.body !== undefined) {
    if (isJsonBody(request)) {
      const json = prettyJson(request.body)
      if (json !== null) args.push(`json=${indent(json, 4)}`)
      else args.push(`data=${JSON.stringify(request.body)}`)
    } else {
      const eq = request.body.indexOf('=')
      if (eq > 0 && request.body.includes('&') && !/^[\[{]/.test(request.body.trim())) {
        const pairs = request.body.split('&').map((item) => {
          const i = item.indexOf('=')
          const key = decodeURIComponent(i >= 0 ? item.slice(0, i) : item)
          const val = decodeURIComponent(i >= 0 ? item.slice(i + 1) : '')
          return [key, val] as const
        })
        const dict = Object.fromEntries(pairs)
        args.push(`data=${indent(pyDict(dict), 4)}`)
      } else {
        args.push(`data=${JSON.stringify(request.body)}`)
      }
    }
  }
  if (request.method === 'GET') {
    lines.push(`res = requests.get(`)
    lines.push(args.map((arg) => indent(arg, 4)).join(',\n'))
    lines.push(')')
  } else {
    lines.push(`res = requests.${func}(`)
    lines.push(args.map((arg) => indent(arg, 4)).join(',\n'))
    lines.push(')')
  }
  lines.push('res.raise_for_status()')
  lines.push('print(res.json())')
  return lines.join('\n')
}

function goString(value: string): string {
  return JSON.stringify(value)
}

function goCode(request: CurlRequest): string {
  const lines: string[] = [
    'package main',
    '',
    'import (',
  ]
  if (request.formFields) {
    lines.push('\t"bytes"')
    lines.push('\t"fmt"')
    lines.push('\t"io"')
    lines.push('\t"mime/multipart"')
    lines.push('\t"net/http"')
  } else {
    lines.push('\t"fmt"')
    lines.push('\t"io"')
    lines.push('\t"net/http"')
    if (request.body !== undefined) lines.push('\t"strings"')
  }
  lines.push(')')
  lines.push('')
  lines.push('func main() {')
  if (request.formFields) {
    lines.push('\tvar body bytes.Buffer')
    lines.push('\twriter := multipart.NewWriter(&body)')
    for (const field of request.formFields) {
      if (field.file) {
        lines.push(`\tfile, _ := writer.CreateFormFile(${goString(field.name)}, ${goString(field.value)})`)
        lines.push('\t_ = file')
      } else {
        lines.push(`\t_ = writer.WriteField(${goString(field.name)}, ${goString(field.value)})`)
      }
    }
    lines.push('\t_ = writer.Close()')
    lines.push('\treq, err := http.NewRequest(' + goString(request.method) + ', ' + goString(request.url) + ', &body)')
    lines.push('\tif err == nil { req.Header.Set("Content-Type", writer.FormDataContentType()) }')
  } else if (request.body !== undefined) {
    lines.push(`\tpayload := ${goString(request.body)}`)
    lines.push('\treq, err := http.NewRequest(' + goString(request.method) + ', ' + goString(request.url) + ', strings.NewReader(payload))')
  } else {
    lines.push('\treq, err := http.NewRequest(' + goString(request.method) + ', ' + goString(request.url) + ', nil)')
  }
  lines.push('\tif err != nil {')
  lines.push('\t\tpanic(err)')
  lines.push('\t}')
  for (const header of request.headers) {
    if (request.formFields && header.name.toLowerCase() === 'content-type') continue
    lines.push(`\treq.Header.Set(${goString(header.name)}, ${goString(header.value)})`)
  }
  lines.push('\tres, err := http.DefaultClient.Do(req)')
  lines.push('\tif err != nil {')
  lines.push('\t\tpanic(err)')
  lines.push('\t}')
  lines.push('\tdefer res.Body.Close()')
  lines.push('\tbody, _ := io.ReadAll(res.Body)')
  lines.push('\tfmt.Println(string(body))')
  lines.push('}')
  return lines.join('\n')
}

export function curlToCode(input: string, target: CurlTarget): string {
  const request = parseCurl(input)
  switch (target) {
    case 'axios':
      return axiosCode(request)
    case 'python':
      return pythonCode(request)
    case 'go':
      return goCode(request)
    default:
      return fetchCode(request)
  }
}
