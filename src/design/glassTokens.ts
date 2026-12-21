/**
 * 主题派生令牌：把 24+1 套主题各自的基色表翻译成界面层 / 动效层要用的 CSS 变量。
 *
 * 设计目标（参考 Apifox / Postman 的专业开发者工具观感）：
 *   - 中性灰画布 + 纯色卡片 + 细描边，只保留极淡的同色系底光，不再有糖果色玻璃；
 *   - 亮色主题使用浅色侧栏（深色主题保持深色侧栏），导航靠主色浅底 + 主色文字表达选中；
 *   - 按钮 / 输入框回到「纯色 + 1px 描边 + 6px 圆角」的扁平控件语言，只随主题主色换色；
 *   - 每条颜色都从 BasePalette 派生，不写死任何主题；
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

/** 按主色色相派生界面与动效令牌 */
export function buildGlassVars(p: BasePalette): Record<string, string> {
  const dark = p.dark
  const tint = hexToRgb(p.surface)
  const alt = hexToRgb(p.alt)
  const bg = hexToRgb(p.bg)
  const text = hexToRgb(p.text)
  const text2 = hexToRgb(p.text2)
  const muted = hexToRgb(p.muted)
  const primary = hexToRgb(p.primary)
  const sidebar = hexToRgb(p.sidebar)
  const white: RGB = [255, 255, 255]
  const black: RGB = [0, 0, 0]
  const neutralCanvas: RGB = dark ? [17, 19, 23] : [246, 247, 249]

  const [h, s] = rgbToHsl(primary)
  // 克制取向：派生色上限压低，避免「糖果色」满屏
  const sat = clamp(s, 0.22, 0.46)

  /* ---------- 1. 画布底色与极淡底光 ---------- */
  const pageBg = mixRgb(bg, neutralCanvas, dark ? 0.55 : 0.72)
  const auraColors: RGB[] = p.aurora
    ? (p.aurora as [string, string, string, string, string]).map(hexToRgb)
    : [
        hslToRgb(h - 20, sat, dark ? 0.3 : 0.9),
        hslToRgb(h + 16, sat, dark ? 0.28 : 0.9),
        hslToRgb(h + 38, sat, dark ? 0.26 : 0.9),
        hslToRgb(h - 38, sat, dark ? 0.28 : 0.9),
        hslToRgb(h, sat, dark ? 0.34 : 0.94),
      ]
  // 只留一层很淡的同色系底光，远看接近中性灰（参考 Apifox 白底微蓝灰）
  const auraAlpha = dark ? [0.16, 0.13, 0.1, 0.1, 0.06] : [0.16, 0.12, 0.08, 0.08, 0.05]
  const aurora = [
    `radial-gradient(46% 44% at 16% 10%, ${rgba(auraColors[0], auraAlpha[0])}, transparent 74%)`,
    `radial-gradient(44% 42% at 86% 8%, ${rgba(auraColors[1], auraAlpha[1])}, transparent 74%)`,
    `radial-gradient(40% 44% at 78% 92%, ${rgba(auraColors[2], auraAlpha[2])}, transparent 76%)`,
    `radial-gradient(42% 42% at 14% 88%, ${rgba(auraColors[3], auraAlpha[3])}, transparent 76%)`,
    `radial-gradient(32% 34% at 54% 52%, ${rgba(auraColors[4], auraAlpha[4])}, transparent 78%)`,
  ].join(', ')

  /* ---------- 2. 表面与描边 ---------- */
  const surface = rgba(tint, dark ? 0.94 : 0.98)
  const surfaceAlt = rgba(alt, dark ? 0.86 : 0.9)
  const border = rgba(text, dark ? 0.14 : 0.1)
  const borderStrong = rgba(text, dark ? 0.26 : 0.2)
  const primarySoft = rgba(primary, dark ? 0.2 : 0.1)
  const codeBg = rgba(mixRgb(tint, dark ? black : [15, 23, 42], dark ? 0.24 : 0.045), 0.92)
  const gutterBg = rgba(mixRgb(tint, dark ? black : [15, 23, 42], dark ? 0.14 : 0.08), 0.9)

  /* ---------- 3. 卡片材质：纯色面板 + 1px 中性描边 + 极轻投影 ---------- */
  const cardBg = rgba(tint, dark ? 0.94 : 0.98)
  const panelBg = rgba(tint, 0.99)
  const cardBorder = dark ? rgba(white, 0.1) : rgba(text, 0.1)
  const rim = dark ? `inset 0 1px 0 ${rgba(white, 0.04)}` : `inset 0 1px 0 ${rgba(white, 0.5)}`
  const shadow = dark
    ? '0 1px 2px rgba(0, 0, 0, 0.32)'
    : `0 1px 2px ${rgba(text, 0.045)}, 0 1px 3px ${rgba(text, 0.03)}`
  // 不再给任何卡片加彩色光晕，保留变量名供样式引用
  const glow = '0 0 0 0 transparent'

  /* ---------- 4. 侧栏：亮色主题浅色侧栏，深色主题深色侧栏 ---------- */
  const sidebarBase = dark ? sidebar : mixRgb(tint, bg, 0.55)
  const sidebarBg = rgba(sidebarBase, 1)
  const sidebarTextColor = dark ? hexToRgb(p.sidebarText) : text2
  const sidebarIconColor = dark ? mixRgb(hexToRgb(p.sidebarText), sidebar, 0.25) : muted
  const sidebarActiveText = dark ? white : primary
  const sidebarHover = dark ? rgba(white, 0.06) : rgba(text, 0.045)
  const sidebarActive = dark ? rgba(primary, 0.24) : rgba(primary, 0.1)
  const sidebarBorder = dark ? rgba(white, 0.08) : rgba(text, 0.08)
  const navActive = sidebarActive
  const navGlow = '0 0 0 0 transparent'
  const navIndicator = rgba(primary, 1)

  /* ---------- 5. 控件：扁平纯色 + 1px 描边 ---------- */
  const btnBg = dark ? rgba(mixRgb(tint, white, 0.05), 0.96) : rgba(tint, 1)
  const btnBgHover = dark
    ? rgba(mixRgb(tint, white, 0.1), 1)
    : rgba(mixRgb(tint, text, 0.035), 1)
  const btnBorder = dark ? rgba(white, 0.16) : rgba(text, 0.16)
  const btnPrimary = rgba(primary, 1)
  const btnPrimaryHover = rgba(mixRgb(primary, dark ? white : black, 0.08), 1)
  const inputBg = dark ? rgba(mixRgb(tint, black, 0.14), 0.96) : rgba(tint, 1)
  const inputFocus = inputBg
  const focusRing = rgba(primary, dark ? 0.32 : 0.16)
  const tooltipBg = dark ? rgba(mixRgb(tint, black, 0.2), 0.96) : rgba([31, 35, 41], 0.94)
  const curtain = dark ? 'rgba(0, 0, 0, 0.55)' : 'rgba(15, 23, 42, 0.38)'
  const curtainSoft = dark ? 'rgba(0, 0, 0, 0.4)' : 'rgba(15, 23, 42, 0.24)'
  const hairline = rgba(text, dark ? 0.1 : 0.08)
  const tableHeadBg = dark ? rgba(white, 0.04) : rgba(text, 0.028)
  const switchOff = dark ? rgba(white, 0.22) : rgba(text, 0.22)

  /* ---------- 6. 动效层（保留少量反馈色） ---------- */
  const orb = `radial-gradient(circle at 34% 28%, ${rgba(mixRgb(primary, white, 0.55))} 0%, ${rgba(mixRgb(primary, white, 0.22))} 42%, ${rgba(primary)} 100%)`
  const orbShadow = dark
    ? '0 2px 6px -2px rgba(0, 0, 0, 0.5)'
    : `0 2px 6px -2px ${rgba(primary, 0.3)}`
  const track = rgba(primary, 1)
  const rail = rgba(text, dark ? 0.18 : 0.12)
  const breathe = `0 2px 8px ${rgba(primary, dark ? 0.24 : 0.14)}`
  const doneBg = rgba(primary, dark ? 0.18 : 0.08)
  const doneFg = rgba(mixRgb(primary, text, dark ? 0.4 : 0.08))
  const doneDot = rgba(primary, 1)
  const ripple = rgba(primary, dark ? 0.5 : 0.4)
  const hoverBorder = dark ? rgba(white, 0.3) : rgba(text, 0.28)
  const btnPrimaryShadow = dark
    ? '0 1px 2px rgba(0, 0, 0, 0.36)'
    : `0 1px 2px ${rgba(primary, 0.22)}`
  const inputInset = rgba(text, 0)
  const switchOn = rgba(primary, 1)
  const chipBg = dark ? rgba(white, 0.07) : rgba(text, 0.055)
  const localCardBg = dark ? rgba(white, 0.06) : rgba(tint, 0.9)
  const localCardBorder = dark ? rgba(white, 0.08) : rgba(text, 0.08)
  const scrollThumb = rgba(text, dark ? 0.32 : 0.22)

  return {
    '--glass-page-bg': rgba(pageBg, 1),
    '--glass-aurora': aurora,
    '--glass-page-veil': rgba(bg, 0.9),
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
    '--glass-sidebar-text': rgba(sidebarTextColor, 1),
    '--glass-sidebar-icon': rgba(sidebarIconColor, 1),
    '--glass-sidebar-active-text': rgba(sidebarActiveText, 1),
    '--glass-sidebar-border': sidebarBorder,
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