export interface ChmodClassInfo {
  key: 'u' | 'g' | 'o'
  label: string
  octal: number
  symbolic: string
  bits: string[]
}

export interface ChmodInfo {
  input: string
  octal: string
  shortOctal: string
  symbolic: string
  lsMode: string
  classes: ChmodClassInfo[]
  special: string[]
  base: string
}

const CLASS_LABELS: Record<'u' | 'g' | 'o', string> = {
  u: '所有者 (u)',
  g: '所属组 (g)',
  o: '其他人 (o)',
}

const BIT_LABELS: [number, string][] = [
  [4, '读'],
  [2, '写'],
  [1, '执行'],
]

function readBits(value: number): string[] {
  return BIT_LABELS.filter(([bit]) => value & bit).map(([, label]) => label)
}

export function octalToSymbolic(octal: string): string {
  const digits = octal.replace(/^0+/, '').padStart(3, '0')
  if (!/^[0-7]{3,4}$/.test(octal.replace(/^0+/, '') || '0')) {
    throw new Error('八进制权限需为 3~4 位 0-7 数字，例如 755 或 0755')
  }
  const special = digits.length === 4 ? Number(digits[0]) : 0
  const rest = digits.slice(-3)
  const chars: string[] = []
  for (let i = 0; i < 3; i += 1) {
    const value = Number(rest[i])
    const exec = (value & 1) !== 0
    chars.push(value & 4 ? 'r' : '-', value & 2 ? 'w' : '-')
    if (i === 0 && special & 4) chars.push(exec ? 's' : 'S')
    else if (i === 1 && special & 2) chars.push(exec ? 's' : 'S')
    else if (i === 2 && special & 1) chars.push(exec ? 't' : 'T')
    else chars.push(exec ? 'x' : '-')
  }
  return chars.join('')
}

function expandWho(who: string): ('u' | 'g' | 'o')[] {
  if (!who || who.includes('a')) return ['u', 'g', 'o']
  const list: ('u' | 'g' | 'o')[] = []
  if (who.includes('u')) list.push('u')
  if (who.includes('g')) list.push('g')
  if (who.includes('o')) list.push('o')
  return list
}

export function applySymbolic(baseOctal: string, spec: string): string {
  const normalizedBase = baseOctal.replace(/^0+/, '') || '0'
  if (!/^[0-7]{3,4}$/.test(normalizedBase)) {
    throw new Error('基础权限需为 3~4 位八进制数字，例如 644')
  }
  let mode = parseInt(normalizedBase, 8)
  const clauses = spec.split(',').map((item) => item.trim()).filter(Boolean)
  if (!clauses.length) throw new Error('请输入符号权限，例如 u+x,go-w')
  for (const clause of clauses) {
    const match = /^([ugoa]*)([+\-=])([rwxXst]*)$/.exec(clause)
    if (!match) throw new Error(`无法解析符号权限片段：${clause}`)
    const [, who, op, perms] = match
    const targets = expandWho(who)
    const specialFlag = perms.includes('s')
    const stickyFlag = perms.includes('t')
    for (const target of targets) {
      const shift = target === 'u' ? 6 : target === 'g' ? 3 : 0
      const current = (mode >> shift) & 7
      let bits = op === '=' ? 0 : current
      const applyBits = (mask: number) => {
        if (op === '-') bits &= ~mask
        else bits |= mask
      }
      if (perms.includes('r')) applyBits(4)
      if (perms.includes('w')) applyBits(2)
      if (perms.includes('x')) applyBits(1)
      if (perms.includes('X')) {
        const anyExec = ((mode >> 6) & 1) || ((mode >> 3) & 1) || (mode & 1)
        if (anyExec || perms.includes('x')) applyBits(1)
      }
      mode = (mode & ~(7 << shift)) | (bits << shift)
      if (target === 'u') {
        if (specialFlag) {
          if (op === '-') mode &= ~0o4000
          else mode |= 0o4000
        } else if (op === '=' || op === '-') mode &= ~0o4000
      } else if (target === 'g') {
        if (specialFlag) {
          if (op === '-') mode &= ~0o2000
          else mode |= 0o2000
        } else if (op === '=' || op === '-') mode &= ~0o2000
      } else if (target === 'o') {
        if (stickyFlag) {
          if (op === '-') mode &= ~0o1000
          else mode |= 0o1000
        } else if (op === '=' || op === '-') mode &= ~0o1000
      }
    }
  }
  return mode.toString(8).padStart(4, '0')
}

function parsePermissionString(value: string): { octal: string; symbolic: string } {
  const cleaned = value.replace(/^-/, '')
  if (!/^[rwxXsStT-]{9}$/.test(cleaned)) throw new Error('权限串需为 9 位，例如 rwxr-xr-x')
  const map: Record<string, number> = { r: 4, w: 2, x: 1, X: 1, s: 1, S: 0, t: 1, T: 0, '-': 0 }
  let mode = 0
  for (let i = 0; i < 3; i += 1) {
    const chunk = cleaned.slice(i * 3, i * 3 + 3)
    let bits = 0
    for (const ch of chunk) {
      if (ch === 's' || ch === 'S') {
        bits |= ch === 's' ? 1 : 0
        mode |= i === 0 ? 0o4000 : 0o2000
      } else if (ch === 't' || ch === 'T') {
        bits |= ch === 't' ? 1 : 0
        mode |= 0o1000
      } else bits |= map[ch] ?? 0
    }
    mode |= bits << ((2 - i) * 3)
  }
  return { octal: mode.toString(8).padStart(4, '0'), symbolic: cleaned }
}

export function parseChmod(input: string, base = '644'): ChmodInfo {
  const raw = input.trim()
  if (!raw) throw new Error('请输入权限，例如 755、rwxr-xr-x 或 u+rwx,go+rx')
  let octal: string
  let symbolic: string
  if (/^[0-7]{3,4}$/.test(raw)) {
    octal = raw.padStart(4, '0')
    symbolic = octalToSymbolic(octal)
  } else if (/^-?[rwxXsStT-]{9}$/.test(raw)) {
    const parsed = parsePermissionString(raw)
    octal = parsed.octal
    symbolic = parsed.symbolic
  } else {
    const parsed = applySymbolic(base, raw)
    octal = parsed
    symbolic = octalToSymbolic(octal)
  }
  const specialDigit = Number(octal[0])
  const classes: ChmodClassInfo[] = (['u', 'g', 'o'] as const).map((key, index) => {
    const offset = index * 3
    const digit = Number(octal[1 + index])
    return {
      key,
      label: CLASS_LABELS[key],
      octal: digit,
      symbolic: symbolic.slice(offset, offset + 3),
      bits: readBits(digit),
    }
  })
  const special: string[] = []
  if (specialDigit & 4) special.push('setuid (执行时以文件所有者身份运行)')
  if (specialDigit & 2) special.push('setgid (执行时以文件所属组身份运行)')
  if (specialDigit & 1) special.push('sticky (仅所有者可删除自己的文件)')
  return {
    input: raw,
    octal,
    shortOctal: octal.replace(/^0+(?=\d{3})/, ''),
    symbolic,
    lsMode: `-${symbolic}`,
    classes,
    special,
    base: base.padStart(4, '0'),
  }
}

export function chmodInfo(input: string, base = '644'): string {
  const lines = input
    .split(/\r?\n|;/)
    .map((item) => item.trim())
    .filter(Boolean)
  if (!lines.length) throw new Error('请输入权限，例如 755、rwxr-xr-x 或 u+rwx,go+rx')
  const blocks = lines.map((line) => {
    const info = parseChmod(line, base)
    const parts = [
      `输入：${info.input}`,
      `八进制：${info.octal}（简写 ${info.shortOctal}）`,
      `符号权限：${info.symbolic}`,
      `ls 权限串：${info.lsMode}`,
      ...info.classes.map(
        (item) => `${item.label}：${item.symbolic} = ${item.octal}（${item.bits.length ? item.bits.join(' + ') : '无权限'}）`,
      ),
      `特殊位：${info.special.length ? info.special.join('、') : '无'}`,
      `命令：chmod ${info.octal} <文件>`,
    ]
    return parts.join('\n')
  })
  return blocks.join('\n\n')
}
