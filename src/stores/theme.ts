import { computed, ref } from 'vue'
import { PALETTES, buildColorVars, type ThemeId } from '@/design/themes'
import { buildGlassVars } from '@/design/glassTokens'
import { toCssVars } from '@/design/tokens'

export type { ThemeId }

export interface ThemeDefinition {
  id: ThemeId
  name: string
  desc: string
  dark: boolean
  /** 设置页缩略图取色：[画布, 卡片, 侧栏, 主色, 正文, 发丝线] */
  swatches: string[]
  /** 圆角档位（px）：基色表未定义时沿用 2 / 3 / 3 */
  radius: { sm: number; base: number; lg: number }
  /** 玻璃质感主题（启用 glass.css 的玻璃卡片、柔光背景与水滴动效层） */
  glass: boolean
  vars: Record<string, string>
}

/**
 * 25 套主题全部由 src/design/themes.ts 的基色表派生，
 * 每套都会真正改变画布、卡片、侧栏、描边与文字，不再只是换主色。
 */
export const themes: ThemeDefinition[] = PALETTES.map((palette) => {
  const vars = { ...toCssVars(buildColorVars(palette)), ...buildGlassVars(palette) }
  return {
    id: palette.id,
    name: palette.name,
    desc: palette.desc,
    dark: palette.dark,
    // 缩略图取色与真实界面一致：[画布, 卡片, 侧栏（亮色主题为浅栏）, 主色, 正文, 描边]
    swatches: [
      vars['--glass-page-bg'] ?? palette.bg,
      palette.surface,
      vars['--glass-sidebar'] ?? palette.sidebar,
      palette.primary,
      palette.text,
      palette.border,
    ],
    radius: palette.radius ?? { sm: 2, base: 3, lg: 3 },
    // 所有主题共用同一套界面层（颜色随主题派生），显式 glass: false 才退回扁平
    glass: palette.glass ?? true,
    vars,
  }
})

const STORAGE_KEY = 'astroman.theme'
const LEGACY_STORAGE_KEYS = ['fbinhttp.theme', 'finkmeter.theme']

export function findTheme(id: string | null | undefined): ThemeDefinition {
  return themes.find((item) => item.id === id) ?? themes[0]
}

export function applyTheme(theme: ThemeDefinition) {
  const root = document.documentElement
  Object.entries(theme.vars).forEach(([key, value]) => root.style.setProperty(key, value))
  root.dataset.theme = theme.id
  // 玻璃层开关：glass.css 的规则统一挂在 html[data-glass='1'] 上（所有主题默认开启）
  root.dataset.glass = theme.glass ? '1' : '0'
  // 明暗标记与主题 id 解耦，供局部深色作用域与方法色使用
  root.dataset.palette = theme.dark ? 'night' : 'paper'
  root.style.colorScheme = theme.dark ? 'dark' : 'light'
}

export function loadThemeId(): ThemeId {
  try {
    const stored =
      localStorage.getItem(STORAGE_KEY) ??
      LEGACY_STORAGE_KEYS.map((key) => localStorage.getItem(key)).find((value) => value)
    if (stored && themes.some((item) => item.id === stored)) return stored as ThemeId
  } catch {
    // localStorage 不可用时回退默认主题
  }
  return 'prism'
}

export function saveThemeId(id: ThemeId) {
  try {
    localStorage.setItem(STORAGE_KEY, id)
    LEGACY_STORAGE_KEYS.forEach((key) => localStorage.removeItem(key))
  } catch {
    // 忽略存储失败
  }
}

/** 全应用共享的当前主题，修改后所有使用方同步更新 */
export const currentThemeId = ref<ThemeId>(loadThemeId())
export const currentTheme = computed<ThemeDefinition>(() => findTheme(currentThemeId.value))

/** 启动时把已保存的主题写入 CSS 变量，避免首屏闪烁 */
export function initTheme() {
  applyTheme(currentTheme.value)
}

export function setTheme(id: ThemeId) {
  currentThemeId.value = id
  applyTheme(findTheme(id))
  saveThemeId(id)
}
