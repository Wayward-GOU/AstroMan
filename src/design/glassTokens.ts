/**
 * 棱镜玻璃派生令牌：把 24+1 套主题各自的基色表翻译成玻璃层 / 动效层要用的 CSS 变量。
 *
 * 设计目标：
 *   - 所有主题共用同一套「柔光玻璃」设计语言，只随主题换颜色（亮色 / 深色分别适配）；
 *   - 每条颜色都从 BasePalette 派生（主色相、画布、卡片、文字），不写死任何主题；
 *   - 结果直接作为内联 CSS 变量写入 <html>，由 glass.css / motion.css 消费。
 *
 * 产出变量统一以 `--glass-` 开头；不参与 scripts/check-contrast.ts 的正文对比度审计
 * （对比度仍以原色板的不透明基色为准）。
 */
import type { BasePalette } from './themes'

type RGB = [number, number, number]

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v))
}

function hexToRgb(hex: string): RGB {
  const h = hex.replace('#', '')
  const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h
  return [
    parseInt(full.slice(0, 2), 16),
    parseInt(full.slice(2, 4), 16),
    parseInt(full.slice(4, 6), 16),
  ]
}

function rgba(rgb: RGB, alpha = 1): string {
  const a = Math.round(clamp(alpha, 0, 1) * 1000) / 1000
  if (a >= 1) return `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`
  return `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${a})`
}

/** 把 b 按比例 t 混入 a（t=0 纯 a，t=1 纯 b） */
function mixRgb(a: RGB, b: RGB, t: number): RGB {
  const k = clamp(t, 0, 1)
  return [
    Math.round(a[0] + (b[0] - a[0]) * k),
    Math.round(a[1] + (b[1] - a[1]) * k),
    Math.round(a[2] + (b[2] - a[2]) * k),
  ]
}

function rgbToHsl([r, g, b]: RGB): [number, number, number] {
  const rn = r / 255
  const gn = g / 255
  const bn = b / 255
  const max = Math.max(rn, gn, bn)
  const min = Math.min(rn, gn, bn)
  const l = (max + min) / 2
  if (max === min) return [0, 0, l]
  const d = max - min
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
  let h: number
  if (max === rn) h = ((gn - bn) / d + (gn < bn ? 6 : 0)) * 60
  else if (max === gn) h = ((bn - rn) / d + 2) * 60
  else h = ((rn - gn) / d + 4) * 60
  return [h, s, l]
}

function hslToRgb(h: number, s: number, l: number): RGB {
  const hh = ((h % 360) + 360) % 360
  const ss = clamp(s, 0, 1)
  const ll = clamp(l, 0, 1)
  const c = (1 - Math.abs(2 * ll - 1)) * ss
  const x = c * (1 - Math.abs(((hh / 60) % 2) - 1))
  const m = ll - c / 2
  let r = 0
  let g = 0
  let b = 0
  if (hh < 60) [r, g, b] = [c, x, 0]
  else if (hh < 120) [r, g, b] = [x, c, 0]
  else if (hh < 180) [r, g, b] = [0, c, x]
  else if (hh < 240) [r, g, b] = [0, x, c]
  else if (hh < 300) [r, g, b] = [x, 0, c]
  else [r, g, b] = [c, 0, x]
  return [
    Math.round((r + m) * 255),
    Math.round((g + m) * 255),
    Math.round((b + m) * 255),
  ]
}

/** 按主色色相派生玻璃与动效令牌 */
export function buildGlassVars(p: BasePalette): Record<string, string> {
  const dark = p.dark
  const tint = hexToRgb(p.surface)
  const alt = hexToRgb(p.alt)
  const bg = hexToRgb(p.bg)
  const text = hexToRgb(p.text)
  const primary = hexToRgb(p.primary)
  const sidebar = hexToRgb(p.sidebar)
  const white: RGB = [255, 255, 255]
  const black: RGB = [0, 0, 0]

  const [h, s] = rgbToHsl(primary)
  // 克制取向：派生色不再强制拉高饱和度（上限 0.56），避免「糖果色」满屏
  const sat = clamp(s, 0.26, 0.56)

  /* ---------- 1. 柔光背景（极光） ---------- */
  // 显式给定柔光斑颜色（棱镜手工调色）；缺省按主色相自动派生一套
  // 柔光只在主色相邻色相内变化（±40°），不再做跨色相的彩虹光斑，密度也压低
  const auraColors: RGB[] = p.aurora
    ? (p.aurora as [string, string, string, string, string]).map(hexToRgb)
    : [
        hslToRgb(h - 20, sat, dark ? 0.3 : 0.87),
        hslToRgb(h + 16, sat, dark ? 0.28 : 0.87),
        hslToRgb(h + 38, sat, dark ? 0.26 : 0.88),
        hslToRgb(h - 38, sat, dark ? 0.28 : 0.88),
        hslToRgb(h, sat, dark ? 0.34 : 0.93),
      ]
  const auraAlpha = dark ? [0.36, 0.32, 0.28, 0.3, 0.18] : [0.46, 0.4, 0.32, 0.34, 0.18]
  const aurora = [
    `radial-gradient(42% 48% at 18% 20%, ${rgba(auraColors[0], auraAlpha[0])}, transparent 72%)`,
    `radial-gradient(44% 46% at 82% 14%, ${rgba(auraColors[1], auraAlpha[1])}, transparent 72%)`,
    `radial-gradient(46% 48% at 74% 84%, ${rgba(auraColors[2], auraAlpha[2])}, transparent 72%)`,
    `radial-gradient(42% 46% at 20% 82%, ${rgba(auraColors[3], auraAlpha[3])}, transparent 72%)`,
    `radial-gradient(34% 36% at 52% 58%, ${rgba(auraColors[4], auraAlpha[4])}, transparent 74%)`,
  ].join(', ')

  /* ---------- 2. 半透明表面 ---------- */
  const surface = rgba(tint, dark ? 0.62 : 0.6)
  const surfaceAlt = rgba(alt, dark ? 0.54 : 0.5)
  const border = rgba(text, dark ? 0.16 : 0.12)
  const borderStrong = rgba(text, dark ? 0.26 : 0.22)
  const primarySoft = rgba(primary, dark ? 0.18 : 0.12)
  const codeBg = rgba(mixRgb(tint, dark ? black : [15, 23, 42], dark ? 0.24 : 0.055), 0.58)
  const gutterBg = rgba(mixRgb(tint, dark ? black : [15, 23, 42], dark ? 0.14 : 0.09), 0.52)

  /* ---------- 3. 玻璃卡片材质 ---------- */
  const cardTop = dark ? mixRgb(tint, white, 0.1) : tint
  const cardBg = `linear-gradient(155deg, ${rgba(cardTop, dark ? 0.72 : 0.74)} 0%, ${rgba(tint, dark ? 0.5 : 0.46)} 46%, ${rgba(dark ? alt : mixRgb(tint, alt, 0.5), dark ? 0.44 : 0.36)} 100%)`
  const panelBg = `linear-gradient(160deg, ${rgba(dark ? mixRgb(tint, white, 0.06) : tint, 0.9)}, ${rgba(tint, 0.8)})`
  const cardBorder = dark ? rgba(white, 0.12) : rgba(white, 0.6)
  const rim = dark
    ? `inset 0 1px 0 ${rgba(white, 0.16)}, inset 1px 0 0 ${rgba(white, 0.08)}, inset 0 0 0 1px ${rgba(white, 0.05)}`
    : `inset 0 1px 0 ${rgba(white, 0.94)}, inset 1px 0 0 ${rgba(white, 0.6)}, inset 0 0 0 1px ${rgba(white, 0.32)}`
  // 阴影以中性灰为主，只留极淡主色反光：工具类界面要「稳」，不做发光糖果盒
  const shadow = dark
    ? `0 1px 2px rgba(0, 0, 0, 0.32), 0 16px 36px -22px rgba(0, 0, 0, 0.56)`
    : `0 1px 2px ${rgba(text, 0.05)}, 0 12px 30px -20px ${rgba(text, 0.18)}`
  const glow = dark
    ? `0 0 0 1px ${rgba(white, 0.06)}, 0 18px 44px -24px ${rgba(primary, 0.26)}`
    : `0 0 0 1px ${rgba(primary, 0.1)}, 0 16px 36px -22px ${rgba(primary, 0.2)}`

  /* ---------- 4. 侧栏磨砂 ---------- */
  const sidebarBg = rgba(sidebar, dark ? 0.9 : 0.86)
  const sidebarHover = rgba(white, 0.07)
  const sidebarActive = rgba(white, 0.12)
  const navActive = rgba(primary, dark ? 0.3 : 0.22)
  const navGlow = `0 6px 14px -10px ${rgba(primary, 0.32)}`

  /* ---------- 5. 控件 ---------- */
  const btnBg = rgba(tint, dark ? 0.72 : 0.62)
  const btnBgHover = rgba(dark ? mixRgb(tint, white, 0.08) : tint, 0.86)
  const btnBorder = dark ? rgba(white, 0.14) : rgba(white, 0.74)
  const btnPrimary = `linear-gradient(180deg, ${rgba(mixRgb(primary, white, dark ? 0.2 : 0.16))} 0%, ${p.primary} 100%)`
  const btnPrimaryHover = `linear-gradient(180deg, ${rgba(mixRgb(primary, white, dark ? 0.3 : 0.26))} 0%, ${rgba(mixRgb(primary, white, 0.06))} 100%)`
  const inputBg = rgba(tint, dark ? 0.62 : 0.6)
  const inputFocus = rgba(dark ? mixRgb(tint, white, 0.06) : tint, dark ? 0.86 : 0.86)
  const focusRing = rgba(primary, dark ? 0.28 : 0.16)
  const tooltipBg = rgba(mixRgb(sidebar, black, 0.18), dark ? 0.82 : 0.88)
  const curtain = dark ? 'rgba(0, 0, 0, 0.5)' : rgba([16, 20, 44], 0.28)
  const curtainSoft = dark ? 'rgba(0, 0, 0, 0.36)' : rgba([16, 20, 44], 0.2)
  const hairline = rgba(text, dark ? 0.12 : 0.14)
  const tableHeadBg = dark ? rgba(white, 0.04) : rgba(tint, 0.36)
  const switchOff = dark ? rgba(white, 0.24) : rgba(text, 0.26)

  /* ---------- 6. 水滴与呼吸（动效层） ---------- */
  const orb = `radial-gradient(circle at 34% 28%, ${rgba(mixRgb(primary, white, 0.9))} 0%, ${rgba(mixRgb(primary, white, 0.62))} 30%, ${rgba(mixRgb(primary, white, 0.3))} 68%, ${p.primary} 100%)`
  const orbShadow = dark
    ? `0 6px 14px -6px rgba(0, 0, 0, 0.55), inset 0 -2px 4px rgba(0, 0, 0, 0.3), inset 0 1px 2px ${rgba(white, 0.5)}`
    : `0 6px 14px -6px ${rgba(primary, 0.3)}, inset 0 -2px 4px ${rgba(mixRgb(primary, black, 0.4), 0.22)}, inset 0 1px 2px ${rgba(white, 0.8)}`
  const track = `linear-gradient(90deg, ${rgba(mixRgb(primary, white, dark ? 0.12 : 0.22))}, ${rgba(primary)})`
  const rail = rgba(text, dark ? 0.18 : 0.14)
  const breathe = `0 6px 16px ${rgba(primary, dark ? 0.3 : 0.18)}`
  const doneBg = `linear-gradient(135deg, ${rgba(primary, dark ? 0.22 : 0.12)}, ${rgba(primary, dark ? 0.1 : 0.05)})`
  const doneFg = rgba(mixRgb(primary, text, dark ? 0.42 : 0.12))
  const doneDot = `radial-gradient(circle at 35% 30%, #ffffff, ${rgba(mixRgb(primary, white, 0.45))} 60%, ${p.primary})`
  const ripple = rgba(primary, dark ? 0.55 : 0.45)
  const hoverBorder = rgba(primary, dark ? 0.42 : 0.34)
  const btnPrimaryShadow = dark
    ? `inset 0 1px 0 ${rgba(white, 0.22)}, 0 4px 12px -8px ${rgba(primary, 0.36)}`
    : `inset 0 1px 0 ${rgba(white, 0.32)}, 0 4px 12px -8px ${rgba(primary, 0.4)}`
  const inputInset = dark ? 'rgba(0, 0, 0, 0.28)' : rgba([40, 52, 112], 0.06)
  const switchOn = `linear-gradient(90deg, ${rgba(mixRgb(primary, white, dark ? 0.12 : 0.16))}, ${rgba(primary)})`
  const navIndicator = `linear-gradient(180deg, ${rgba(mixRgb(primary, white, 0.5))}, ${rgba(primary)})`
  const chipBg = dark ? rgba(white, 0.08) : rgba(white, 0.55)
  const localCardBg = rgba(white, 0.08)
  const localCardBorder = rgba(white, 0.12)
  const scrollThumb = rgba(text, dark ? 0.3 : 0.3)

  return {
    '--glass-aurora': aurora,
    '--glass-page-veil': rgba(bg, 0.82),
    '--glass-surface': surface,
    '--glass-surface-alt': surfaceAlt,
    '--glass-border': border,
    '--glass-border-strong': borderStrong,
    '--glass-primary-soft': primarySoft,
    '--glass-code-bg': codeBg,
    '--glass-gutter-bg': gutterBg,
    '--glass-card-bg': cardBg,
    '--glass-panel-bg': panelBg,
    '--glass-card-border': cardBorder,
    '--glass-rim': rim,
    '--glass-shadow': shadow,
    '--glass-glow': glow,
    '--glass-sidebar': sidebarBg,
    '--glass-sidebar-hover': sidebarHover,
    '--glass-sidebar-active': sidebarActive,
    '--glass-nav-active': navActive,
    '--glass-nav-glow': navGlow,
    '--glass-btn-bg': btnBg,
    '--glass-btn-bg-hover': btnBgHover,
    '--glass-btn-border': btnBorder,
    '--glass-btn-primary': btnPrimary,
    '--glass-btn-primary-hover': btnPrimaryHover,
    '--glass-input-bg': inputBg,
    '--glass-input-focus': inputFocus,
    '--glass-focus-ring': focusRing,
    '--glass-tooltip-bg': tooltipBg,
    '--glass-curtain': curtain,
    '--glass-curtain-soft': curtainSoft,
    '--glass-hairline': hairline,
    '--glass-table-head-bg': tableHeadBg,
    '--glass-switch-off': switchOff,
    '--glass-orb': orb,
    '--glass-orb-shadow': orbShadow,
    '--glass-track': track,
    '--glass-rail': rail,
    '--glass-breathe-shadow': breathe,
    '--glass-done-bg': doneBg,
    '--glass-done-fg': doneFg,
    '--glass-done-dot': doneDot,
    '--glass-ripple': ripple,
    '--glass-hover-border': hoverBorder,
    '--glass-btn-primary-shadow': btnPrimaryShadow,
    '--glass-input-inset': inputInset,
    '--glass-switch-on': switchOn,
    '--glass-nav-indicator': navIndicator,
    '--glass-chip-bg': chipBg,
    '--glass-local-card-bg': localCardBg,
    '--glass-local-card-border': localCardBorder,
    '--glass-scroll-thumb': scrollThumb,
    '--glass-surface-solid': p.surface,
    '--glass-surface-alt-solid': p.alt,
    '--glass-panel-solid': p.surface,
  }
}