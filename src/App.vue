<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type Component } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { theme as AntTheme } from 'ant-design-vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import {
  ApiOutlined,
  AppstoreOutlined,
  ClusterOutlined,
  ExperimentOutlined,
  FolderOpenOutlined,
  HistoryOutlined,
  SettingOutlined,
  SafetyCertificateOutlined,
  LineChartOutlined,
  ToolOutlined,
  ThunderboltOutlined,
  PlayCircleOutlined,
  SearchOutlined,
  EnterOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
  ArrowLeftOutlined,
  CloseOutlined,
  ScheduleOutlined,
  DatabaseOutlined,
} from '@ant-design/icons-vue'
import AppLogo from '@/components/AppLogo.vue'
import AstroBuddy from '@/components/AstroBuddy.vue'
import AstroBuddyIcon from '@/components/AstroBuddyIcon.vue'
import AiAssistDrawer from '@/components/AiAssistDrawer.vue'
import ErrorDialog from '@/components/ErrorDialog.vue'
import NotesReminderHost from '@/components/notes/NotesReminderHost.vue'
import InviteModalHost from '@/components/cluster/InviteModalHost.vue'
import HangzaiTaskDock from '@/components/HangzaiTaskDock.vue'
import PrismSplash from '@/components/PrismSplash.vue'
import { flyDropletFromEvent } from '@/design/droplet'
import { currentTheme, currentThemeId, setTheme, themes } from '@/stores/theme'
import { staticTokens, type ColorKey } from '@/design/tokens'
import { nightColors, paperColors } from '@/design/themes'
import { canGoBack, previousEntry, stepBack } from '@/stores/navHistory'
import { useZoom } from '@/composables/useZoom'
import { isMac, shortcutText } from '@/utils/platform'
import { checkForUpdates, isAutoUpdateEnabled } from '@/utils/updater'
import { useNotesStore } from '@/stores/notes'
import { useHangzaiTaskStore } from '@/stores/hangzaiTask'
import { KEEP_ALIVE_MAX, KEEP_ALIVE_VIEWS } from '@/router/keepAlive'

const keepAliveInclude = [...KEEP_ALIVE_VIEWS, 'AiAssistant']

const appVersion = __APP_VERSION__

/** 1 秒棱镜开屏：只在玻璃主题（默认棱镜）下播放，动效关闭时由组件自行跳过 */
const showSplash = ref(currentTheme.value.glass)

const route = useRoute()
const router = useRouter()
const notesStore = useNotesStore()
const hangzaiTask = useHangzaiTaskStore()
const isBare = computed(
  () =>
    Boolean(route.meta.bare) ||
    // 独立压测窗口（stress-*）不显示主窗口侧边栏
    (route.path === '/stress' && (route.query.newWindow === '1' || route.query.newWindow === 'true')),
)

let notesTicker: number | undefined
let unlistenNotesChanged: UnlistenFn | null = null
let unlistenNotesOpen: UnlistenFn | null = null

/* ---------- 全局返回 ---------- */
const backKeyText = isMac ? '⌥ ←' : 'Alt + ←'

function goBackPage() {
  const target = stepBack()
  if (target) router.push(target)
}

/* 缩放：与 Postman / Apifox 一致——没有常驻的加减按钮。
   只保留快捷键、命令面板与设置页滑块。
   刻意不接 Ctrl/⌘+滚轮：macOS 触控板双指捏合产生的正是带 ctrlKey 的 wheel 事件，
   一次随手捏合就能把缩放连打十几档按到底，且会被持久化，下次打开界面只有一半。 */
const {
  zoomPercent,
  noticeVisible: zoomNotice,
  zoomIn,
  zoomOut,
  resetZoom,
  setZoomPercent,
  applyStoredZoom,
} = useZoom()

function onZoomHotkey(event: KeyboardEvent) {
  if (isBare.value) return
  if (event.altKey) return
  const modifier = isMac ? event.metaKey : event.ctrlKey
  if (!modifier) return
  if (event.key === '=' || event.key === '+') {
    event.preventDefault()
    zoomIn()
  } else if (event.key === '-' || event.key === '_') {
    event.preventDefault()
    zoomOut()
  } else if (event.key === '0') {
    event.preventDefault()
    resetZoom()
  }
}

/* ---------- 侧边栏导航 ---------- */
// 必须声明在命令面板的 computed / watch 之前，否则 watch 首次求值会触发 TDZ
interface NavItem {
  key: string
  label: string
  hint: string
  to: string
  icon: Component
  group: string
}

const navs: NavItem[] = [
  { key: 'home', label: '工作台', hint: '概览与快速入口', to: '/', icon: AppstoreOutlined, group: '调试' },
  { key: 'projects', label: '项目管理', hint: '项目 · 集合 · 环境', to: '/projects', icon: FolderOpenOutlined, group: '调试' },
  { key: 'stress', label: '压测', hint: '选择接口发起压测', to: '/stress', icon: ThunderboltOutlined, group: '测试' },
  { key: 'cluster', label: '分布式压测', hint: '多机施压 · 配对码 · 合并报告', to: '/cluster', icon: ClusterOutlined, group: '测试' },
  { key: 'pools', label: '数据池', hint: '参数 / Token 池 · 健康度 · 启停', to: '/pools', icon: DatabaseOutlined, group: '测试' },
  { key: 'capture', label: '抓包', hint: 'HTTP/HTTPS 录制 · 改包 · 重发', to: '/capture', icon: ApiOutlined, group: '测试' },
  { key: 'runner', label: '批量运行', hint: '集合 Runner · 数据驱动', to: '/runner', icon: PlayCircleOutlined, group: '测试' },
  { key: 'automation', label: '自动化测试', hint: '套件 · 断言 · Python · 报告', to: '/automation', icon: ExperimentOutlined, group: '测试' },
  { key: 'notes', label: '记事本', hint: '待办 · 提醒 · 截图生成', to: '/notes', icon: ScheduleOutlined, group: '智能' },
  { key: 'ai', label: '航仔', hint: 'AI 助手 · 自动建请求并分析', to: '/ai', icon: AstroBuddyIcon, group: '智能' },
  { key: 'history', label: '历史记录', hint: '数据概览 · 最近发送记录', to: '/history', icon: HistoryOutlined, group: '智能' },
  { key: 'monitor', label: '系统监视', hint: 'CPU · 内存 · 磁盘 · 网络', to: '/monitor', icon: LineChartOutlined, group: '系统' },
  { key: 'tools', label: '工具箱', hint: 'JSON · 加解密 · 时间戳', to: '/tools', icon: ToolOutlined, group: '系统' },
  { key: 'settings', label: '设置', hint: '应用与数据', to: '/settings', icon: SettingOutlined, group: '系统' },
]

const navGroups = computed(() => {
  const groups: { name: string; items: NavItem[] }[] = []
  navs.forEach((item) => {
    let bucket = groups.find((entry) => entry.name === item.group)
    if (!bucket) {
      bucket = { name: item.group, items: [] }
      groups.push(bucket)
    }
    bucket.items.push(item)
  })
  return groups
})

/* ---------- 侧边栏折叠 ---------- */
const SIDEBAR_KEY = 'astroman:sidebar-collapsed'
const NARROW_BREAKPOINT = 1180
/** 低于此宽度侧边栏改为抽屉，主内容独占整屏（1366×768@150% 也能放下） */
const DRAWER_BREAKPOINT = 1024

const sidebarPinned = ref(false)
try {
  sidebarPinned.value = localStorage.getItem(SIDEBAR_KEY) === '1'
} catch {
  // localStorage 不可用时使用默认展开态
}
const windowNarrow = ref(false)
const windowDrawer = ref(false)
const sidebarDrawerOpen = ref(false)
const sidebarCollapsed = computed(
  () => !windowDrawer.value && (windowNarrow.value || sidebarPinned.value),
)

function syncSidebarWidth() {
  const width = window.innerWidth
  windowDrawer.value = width < DRAWER_BREAKPOINT
  windowNarrow.value = width < NARROW_BREAKPOINT
  if (!windowDrawer.value) sidebarDrawerOpen.value = false
}

function openSidebarDrawer() {
  sidebarDrawerOpen.value = true
}

function closeSidebarDrawer() {
  sidebarDrawerOpen.value = false
}

/** 全局动效开关：localStorage 里记 off 时关掉所有非必要动画 */
function applyMotionPreference() {
  let off = false
  try {
    off = localStorage.getItem('fm-motion') === 'off'
  } catch {
    // localStorage 不可用时跟随系统 prefers-reduced-motion
  }
  document.documentElement.dataset.motion = off ? 'off' : 'on'
}

watch(
  () => route.fullPath,
  () => closeSidebarDrawer(),
)

/* ---------- 主内容区滚动位置：路由级缓存，返回时恢复上次停留位置 ---------- */
const mainEl = ref<HTMLElement | null>(null)
const scrollPositions = new Map<string, number>()
let lastScrollPath = route.fullPath
let scrollRestoreToken = 0

watch(
  () => route.fullPath,
  async (to) => {
    if (mainEl.value && !route.meta.bare) {
      scrollPositions.set(lastScrollPath, mainEl.value.scrollTop)
    }
    lastScrollPath = to
    const token = ++scrollRestoreToken
    await nextTick()
    playRouteZoom()
    requestAnimationFrame(() => {
      if (token !== scrollRestoreToken || !mainEl.value) return
      mainEl.value.scrollTop = scrollPositions.get(to) ?? 0
    })
  },
)

/* ---------- 路由切换 0.2 秒原位缩放 ---------- */
let zoomTimer: number | undefined
function playRouteZoom() {
  const el = mainEl.value?.firstElementChild as HTMLElement | null
  if (!el) return
  el.classList.remove('route-zoom-enter')
  // 强制回流，让同一次导航的重复触发也能重新播动画
  void el.offsetWidth
  el.classList.add('route-zoom-enter')
  if (zoomTimer) window.clearTimeout(zoomTimer)
  zoomTimer = window.setTimeout(() => el.classList.remove('route-zoom-enter'), 300)
}

/** 侧栏切换页面：从点击的导航图标飞一颗水滴到主内容区（跨区域操作反馈） */
function onNavClick(event: MouseEvent) {
  flyDropletFromEvent(event, '.main')
}

function toggleSidebar() {
  if (windowDrawer.value) {
    closeSidebarDrawer()
    return
  }
  if (windowNarrow.value) {
    // 窄窗口下强制展开会把内容挤没，先让窗口变宽再展开
    windowNarrow.value = false
    sidebarPinned.value = false
    try {
      localStorage.setItem(SIDEBAR_KEY, '0')
    } catch {
      // 忽略存储失败
    }
    return
  }
  sidebarPinned.value = !sidebarPinned.value
  try {
    localStorage.setItem(SIDEBAR_KEY, sidebarPinned.value ? '1' : '0')
  } catch {
    // 忽略存储失败
  }
}

/* ---------- 命令面板 ---------- */
interface PaletteItem {
  key: string
  label: string
  hint: string
  group: string
  run: () => void
}

const paletteOpen = ref(false)
const paletteQuery = ref('')
const paletteIndex = ref(0)
const paletteInput = ref<{ focus: () => void } | null>(null)

function go(path: string) {
  router.push(path)
}

function cycleTheme() {
  const index = themes.findIndex((item) => item.id === currentThemeId.value)
  const next = themes[(index + 1) % themes.length]
  setTheme(next.id)
}

const paletteCommands = computed<PaletteItem[]>(() => [
  ...navs.map((item) => ({
    key: `nav-${item.key}`,
    label: item.label,
    hint: item.hint,
    group: '页面',
    run: () => go(item.to),
  })),
  ...(canGoBack.value
    ? [
        {
          key: 'nav-back',
          label: '返回上一页',
          hint: previousEntry.value ? `回到 ${previousEntry.value.label}` : '回到上一次停留的页面',
          group: '页面',
          run: goBackPage,
        },
      ]
    : []),
  {
    key: 'theme',
    label: '切换主题',
    hint: `当前：${currentTheme.value.name}`,
    group: '外观',
    run: cycleTheme,
  },
  { key: 'zoom-in', label: '放大界面', hint: shortcutText('+'), group: '外观', run: zoomIn },
  { key: 'zoom-out', label: '缩小界面', hint: shortcutText('-'), group: '外观', run: zoomOut },
  { key: 'zoom-reset', label: '恢复 100%', hint: shortcutText('0'), group: '外观', run: resetZoom },
  {
    key: 'update',
    label: '检查更新',
    hint: '从 GitHub 获取最新版本',
    group: '应用',
    run: () => {
      checkForUpdates({ silent: false })
    },
  },
])

const paletteFiltered = computed(() => {
  const query = paletteQuery.value.trim().toLowerCase()
  if (!query) return paletteCommands.value
  return paletteCommands.value.filter(
    (item) => item.label.toLowerCase().includes(query) || item.hint.toLowerCase().includes(query),
  )
})

watch(paletteFiltered, () => {
  paletteIndex.value = 0
})

function openPalette() {
  paletteQuery.value = ''
  paletteIndex.value = 0
  paletteOpen.value = true
  nextTick(() => paletteInput.value?.focus())
}

function runPalette(index: number) {
  const item = paletteFiltered.value[index]
  if (!item) return
  paletteOpen.value = false
  item.run()
}

function onPaletteKeydown(event: KeyboardEvent) {
  if (event.key === 'ArrowDown') {
    event.preventDefault()
    if (!paletteFiltered.value.length) return
    paletteIndex.value = (paletteIndex.value + 1) % paletteFiltered.value.length
  } else if (event.key === 'ArrowUp') {
    event.preventDefault()
    if (!paletteFiltered.value.length) return
    paletteIndex.value =
      (paletteIndex.value - 1 + paletteFiltered.value.length) % paletteFiltered.value.length
  } else if (event.key === 'Enter') {
    event.preventDefault()
    runPalette(paletteIndex.value)
  }
}

function onGlobalHotkey(event: KeyboardEvent) {
  if (isBare.value) return
  // Alt + ← 返回上一次停留的页面（桌面软件通用习惯）
  if (event.altKey && !event.ctrlKey && !event.metaKey && event.key === 'ArrowLeft') {
    if (canGoBack.value) {
      event.preventDefault()
      goBackPage()
    }
    return
  }
  const modifier = isMac ? event.metaKey : event.ctrlKey
  if (!modifier || event.altKey) return
  const key = event.key.toLowerCase()
  if (key === 'k') {
    event.preventDefault()
    if (paletteOpen.value) {
      paletteOpen.value = false
    } else {
      openPalette()
    }
    return
  }
  // Ctrl / ⌘ + 1..8 直达对应页面
  if (/^[1-9]$/.test(key)) {
    const target = navs[Number(key) - 1]
    if (!target) return
    event.preventDefault()
    go(target.to)
  }
}

function groupPalette(items: PaletteItem[]) {
  const groups: { group: string; items: { item: PaletteItem; index: number }[] }[] = []
  items.forEach((item, index) => {
    let bucket = groups.find((entry) => entry.group === item.group)
    if (!bucket) {
      bucket = { group: item.group, items: [] }
      groups.push(bucket)
    }
    bucket.items.push({ item, index })
  })
  return groups
}

onMounted(() => {
  applyMotionPreference()
  if (isBare.value) return
  applyStoredZoom()
  syncSidebarWidth()
  window.addEventListener('resize', syncSidebarWidth)
  window.addEventListener('keydown', onZoomHotkey)
  window.addEventListener('keydown', onGlobalHotkey)

  // 记事本角标：启动加载一次，之后每分钟与窗口重新可见时刷新
  void notesStore.loadSettings()
  void notesStore.refreshCounts()
  notesTicker = window.setInterval(() => {
    notesStore.touchNow()
    void notesStore.refreshCounts()
  }, 60_000)
  document.addEventListener('visibilitychange', onNotesVisible)
  void (async () => {
    try {
      unlistenNotesChanged = await listen<{ reason?: string }>('notes:changed', (event) => {
        void notesStore.refreshCounts()
        if (event.payload?.reason === 'settings') void notesStore.loadSettings()
      })
    } catch {
      // 浏览器预览没有 Tauri 事件，跳过即可
    }
    try {
      unlistenNotesOpen = await listen('notes:open', () => {
        go('/notes')
      })
    } catch {
      // 同上
    }
  })()

  // 启动后静默检查一次 GitHub 最新版本，有更新才提示
  if (isAutoUpdateEnabled()) {
    window.setTimeout(() => {
      checkForUpdates({ silent: true })
    }, 5000)
  }
})

function onNotesVisible() {
  if (document.visibilityState !== 'visible') return
  notesStore.touchNow()
  void notesStore.refreshCounts()
}

onBeforeUnmount(() => {
  if (notesTicker) window.clearInterval(notesTicker)
  document.removeEventListener('visibilitychange', onNotesVisible)
  unlistenNotesChanged?.()
  unlistenNotesOpen?.()
  window.removeEventListener('resize', syncSidebarWidth)
  window.removeEventListener('keydown', onZoomHotkey)
  window.removeEventListener('keydown', onGlobalHotkey)
})

const activeKey = computed(() => {
  const path = route.path
  if (path.startsWith('/stress')) return 'stress'
  if (path.startsWith('/cluster')) return 'cluster'
  if (path.startsWith('/plans')) return 'stress'
  if (path.startsWith('/pools')) return 'pools'
  if (path.startsWith('/reports')) return 'stress'
  if (path.startsWith('/capture')) return 'capture'
  if (path.startsWith('/runner')) return 'runner'
  if (path.startsWith('/projects')) return 'projects'
  if (path.startsWith('/project/')) return 'projects'
  if (path.startsWith('/automation')) return 'automation'
  if (path.startsWith('/notes')) return 'notes'
  if (path.startsWith('/ai')) return 'ai'
  if (path.startsWith('/history')) return 'history'
  if (path.startsWith('/monitor')) return 'monitor'
  if (path.startsWith('/tools')) return 'tools'
  if (path === '/settings') return 'settings'
  return 'home'
})

const theme = computed(() => {
  // 密度本次不动（保持 32/34），统一到 30 留到 P2 单独回归
  const controlHeight = isMac ? 32 : 34
  const current = currentTheme.value
  const vars = current.vars
  // 取色器：主题 vars 优先，缺键时按当前明暗组回退。
  // 不能直接写 vars['--fm-x']：C1 阶段 21 套旧主题还没有 border-control /
  // brass / brass-text，直接取值是 undefined，AntD 会退回默认算法色。
  // 也不能从 vars 取 font-sans / radius / gap —— 它们属于静态令牌，不在 vars 里。
  const base = current.dark ? nightColors : paperColors
  const c = (key: ColorKey) => vars[`--fm-${key}`] ?? base[key]
  // 只有显式定义了投影的主题才启用 antd 浮层投影
  const hasShadow = (vars['--fm-shadow'] ?? base.shadow) !== 'none'

  return {
    algorithm: AntTheme[current.dark ? 'darkAlgorithm' : 'defaultAlgorithm'],
    token: {
      /* 语义色 */
      colorPrimary: c('primary'),
      colorInfo: c('primary'),
      colorSuccess: c('success'),
      colorWarning: c('warning'),
      colorError: c('danger'),
      colorLink: c('primary'),

      /* 文字三级 */
      colorText: c('text'),
      colorTextSecondary: c('text-2'),
      colorTextTertiary: c('muted'),
      colorTextQuaternary: c('muted'),
      colorTextPlaceholder: c('muted'),

      /* 描边：控件描边与发丝线必须分开 —— 本次最关键的一处修正 */
      colorBorder: c('border-control'),
      colorBorderSecondary: c('border'),
      colorSplit: c('border'),

      /* 底色 */
      colorBgLayout: c('bg'),
      colorBgContainer: c('surface'),
      colorBgElevated: c('surface'),
      colorFillQuaternary: c('surface-alt'),
      colorFillTertiary: c('surface-alt'),

      /* 形态 */
      borderRadius: current.radius.base,
      borderRadiusLG: current.radius.lg,
      borderRadiusSM: current.radius.sm,
      borderRadiusXS: current.radius.sm,
      fontSize: 13,
      fontFamily: staticTokens['font-sans'],
      lineHeight: 1.7,

      /* 投影：纸感主题 --fm-shadow 为 none（保持原有「去投影」观感），
         带投影的主题（如清透）才启用，避免 23 套旧主题的浮层同时变重 */
      boxShadow: hasShadow ? c('shadow') : 'none',
      boxShadowSecondary: hasShadow ? c('shadow-lg') : 'none',
      boxShadowTertiary: hasShadow ? c('shadow-sm') : 'none',

      /* 动效 */
      motionDurationFast: '0.12s',
      motionDurationMid: '0.18s',
      motionDurationSlow: '0.24s',
      motionEaseOut: 'cubic-bezier(0.2, 0.8, 0.2, 1)',

      wireframe: false,
    },
    components: {
      Button: {
        controlHeight,
        fontWeight: 500,
        primaryShadow: 'none',
        defaultShadow: 'none',
        dangerShadow: 'none',
        defaultBorderColor: c('border-control'),
        defaultColor: c('text'),
      },
      Input: {
        controlHeight,
        activeShadow: 'none',
        activeBorderColor: c('primary'),
        hoverBorderColor: c('border-strong'),
        paddingInline: 10,
      },
      InputNumber: { controlHeight, activeShadow: 'none' },
      Select: {
        controlHeight,
        optionSelectedBg: c('primary-soft'),
        optionSelectedColor: c('primary'),
        optionActiveBg: c('surface-alt'),
      },
      Table: {
        headerBg: c('surface-alt'),
        headerColor: c('muted'),
        headerSplitColor: 'transparent',
        borderColor: c('border'),
        rowHoverBg: c('surface-alt'),
        cellPaddingBlock: 8,
        cellPaddingInline: 16,
        footerBg: c('surface'),
      },
      Tabs: {
        itemSelectedColor: c('primary'),
        itemHoverColor: c('text'),
        inkBarColor: c('primary'),
        titleFontSize: 12.5,
        horizontalItemPadding: '9px 0',
        horizontalItemGutter: 24,
      },
      Collapse: {
        headerBg: 'transparent',
        contentBg: 'transparent',
        headerPadding: '0 16px',
      },
      Modal: {
        contentBg: c('surface'),
        headerBg: c('surface'),
        titleFontSize: 16,
      },
      Drawer: { colorBgElevated: c('surface') },
      Tag: { defaultBg: c('surface-alt'), defaultColor: c('muted'), borderRadiusSM: 2 },
      Tree: {
        nodeSelectedBg: c('primary-soft'),
        nodeHoverBg: c('surface-alt'),
        titleHeight: 28,
      },
      Menu: {
        itemSelectedBg: c('primary-soft'),
        itemSelectedColor: c('primary'),
        itemHoverBg: c('surface-alt'),
      },
      Dropdown: { paddingBlock: 4 },
      Tooltip: { colorBgSpotlight: c('text'), colorTextLightSolid: c('surface') },
      Message: { contentBg: c('surface') },
      Notification: { colorBgElevated: c('surface') },
      Pagination: { itemActiveBg: c('surface-alt') },
      Progress: { defaultColor: c('primary'), remainingColor: c('border') },
      Empty: { colorTextDescription: c('muted') },
      Steps: { colorPrimary: c('primary') },
      Alert: { defaultPadding: '8px 12px' },
      Descriptions: { labelBg: c('surface-alt') },
      Segmented: { itemSelectedBg: c('surface'), trackBg: c('surface-alt') },
      Switch: { colorPrimary: c('primary') },
      Checkbox: { colorPrimary: c('primary') },
      Radio: { colorPrimary: c('primary') },
      Slider: { trackBg: c('primary'), handleColor: c('primary') },
    },
  }
})
</script>

<template>
  <a-config-provider :theme="theme">
    <router-view v-if="isBare" />
    <div v-else class="shell">
      <button
        v-if="windowDrawer"
        class="sider-fab"
        type="button"
        aria-label="打开导航菜单"
        @click="openSidebarDrawer"
      >
        <MenuUnfoldOutlined />
      </button>
      <div
        v-if="windowDrawer && sidebarDrawerOpen"
        class="sider-backdrop"
        @click="closeSidebarDrawer"
      />
      <aside
        class="sider"
        :class="{ collapsed: sidebarCollapsed, drawer: windowDrawer, 'drawer-open': sidebarDrawerOpen }"
        :aria-hidden="windowDrawer && !sidebarDrawerOpen ? 'true' : undefined"
      >
        <button
          v-if="windowDrawer"
          class="sider-drawer-close"
          type="button"
          aria-label="关闭导航菜单"
          @click="closeSidebarDrawer"
        >
          <CloseOutlined />
        </button>
        <div class="brand">
          <AppLogo :size="34" />
          <div class="brand-text">
            <span class="brand-name">AstroMan</span>
            <span class="brand-sub">API 调试 · 压测</span>
          </div>
        </div>

        <a-tooltip
          :title="
            canGoBack
              ? `返回「${previousEntry?.label ?? '上一页'}」 · ${backKeyText}`
              : '还没有可返回的页面'
          "
          placement="right"
        >
          <button
            class="nav-back"
            :class="{ disabled: !canGoBack }"
            type="button"
            :aria-disabled="!canGoBack"
            @click="canGoBack && goBackPage()"
          >
            <span class="nav-back-badge">
              <ArrowLeftOutlined class="nav-back-icon" />
            </span>
            <span class="nav-back-text">
              <span class="nav-back-label">返回</span>
              <span class="nav-back-target">{{ previousEntry?.label }}</span>
            </span>
          </button>
        </a-tooltip>

        <nav class="nav">
          <div v-for="group in navGroups" :key="group.name" class="nav-section">
            <div class="nav-label">{{ group.name }}</div>
            <a-tooltip
              v-for="item in group.items"
              :key="item.key"
              :title="sidebarCollapsed ? item.label : undefined"
              placement="right"
              :mouse-enter-delay="0.08"
            >
              <router-link
                :to="item.to"
                class="nav-item"
                @click="onNavClick"
                :class="{ active: activeKey === item.key }"
                :aria-label="item.label"
                :title="sidebarCollapsed ? undefined : `${item.label} · ${item.hint}`"
              >
                <span class="nav-icon">
                  <component :is="item.icon" />
                </span>
                <span class="nav-text">
                  <span class="nav-name">{{ item.label }}</span>
                </span>
                <span v-if="item.key === 'notes' && notesStore.badge" class="nav-badge">
                  {{ notesStore.badge }}
                </span>
                <span
                  v-if="item.key === 'ai' && hangzaiTask.active"
                  class="nav-live"
                  :title="hangzaiTask.phaseText"
                />
                <span class="nav-indicator" />
              </router-link>
            </a-tooltip>
          </div>
        </nav>

        <div class="sider-foot">
          <div class="foot-row">
            <a-tooltip title="展开侧边栏" placement="right" :disabled="!sidebarCollapsed">
              <button class="sider-toggle" type="button" @click="toggleSidebar">
                <MenuUnfoldOutlined v-if="sidebarCollapsed" />
                <MenuFoldOutlined v-else />
                <span v-if="!sidebarCollapsed" class="toggle-label">收起</span>
              </button>
            </a-tooltip>
            <!-- 只有缩放不是 100% 时才出现：默认状态下侧边栏保持干净；
                 点一下直接回到 100%，任意档位在设置页用滑块调 -->
            <a-tooltip
              v-if="zoomPercent !== 100"
              title="界面已缩放，点击恢复 100%"
              placement="top"
            >
              <button
                class="zoom-chip"
                type="button"
                :aria-label="`界面缩放 ${zoomPercent}%，点击恢复 100%`"
                @click="resetZoom"
              >
                {{ zoomPercent }}%
              </button>
            </a-tooltip>
          </div>
          <div class="local-card">
            <SafetyCertificateOutlined class="local-icon" />
            <div>
              <div class="local-title">纯本地运行</div>
              <div class="local-desc">数据只保存在这台电脑</div>
            </div>
          </div>
          <div class="version">AstroMan v{{ appVersion }} · Desktop</div>
        </div>
      </aside>

      <main ref="mainEl" class="main">
        <router-view v-slot="{ Component }">
          <keep-alive :include="keepAliveInclude" :max="KEEP_ALIVE_MAX + 1">
            <component :is="Component" />
          </keep-alive>
        </router-view>
      </main>

      <transition name="zoom-fade">
        <div v-if="zoomNotice" class="zoom-notice">{{ zoomPercent }}%</div>
      </transition>

      <AstroBuddy v-if="!route.path.startsWith('/ai')" @open="go('/ai')" />
      <HangzaiTaskDock v-if="!route.path.startsWith('/ai')" @open="go('/ai')" />

      <a-modal
        v-model:open="paletteOpen"
        :footer="null"
        :closable="false"
        :width="560"
        wrap-class-name="palette-wrap"
      >
        <div class="palette">
          <div class="palette-search">
            <SearchOutlined class="palette-icon" />
            <input
              ref="paletteInput"
              v-model="paletteQuery"
              class="palette-input"
              placeholder="搜索页面或操作…"
              @keydown="onPaletteKeydown"
            />
            <span class="palette-kbd">{{ shortcutText('K') }}</span>
          </div>
          <div class="palette-list">
            <template v-for="group in groupPalette(paletteFiltered)" :key="group.group">
              <div class="palette-group">{{ group.group }}</div>
              <button
                v-for="entry in group.items"
                :key="entry.item.key"
                type="button"
                class="palette-item"
                :class="{ active: entry.index === paletteIndex }"
                @mouseenter="paletteIndex = entry.index"
                @click="runPalette(entry.index)"
              >
                <span class="palette-label">{{ entry.item.label }}</span>
                <span class="palette-hint">{{ entry.item.hint }}</span>
                <EnterOutlined v-if="entry.index === paletteIndex" class="palette-enter" />
              </button>
            </template>
            <div v-if="!paletteFiltered.length" class="palette-empty">没有匹配的命令</div>
          </div>
        </div>
      </a-modal>

      <PrismSplash v-if="showSplash" @done="showSplash = false" />
      <NotesReminderHost />
      <InviteModalHost />
      <AiAssistDrawer />
      <ErrorDialog />
    </div>
  </a-config-provider>
</template>

<style scoped>
.shell {
  display: flex;
  height: 100%;
  background: var(--fm-bg);
}

.sider {
  width: 186px;
  flex-shrink: 0;
  background: var(--fm-sidebar);
  color: var(--fm-sidebar-text);
  display: flex;
  flex-direction: column;
  padding: 14px 10px 12px;
  border-right: 1px solid var(--fm-border);
  /* 只过渡颜色：宽度/内边距动画会让 WebView2 在折叠瞬间留下旧合成层，
     表现为返回按钮或导航图标残影压在内容区上 */
  transition: background 0.2s ease, border-color 0.2s ease;
  overflow: hidden;
  contain: layout paint;
  isolation: isolate;
}

.sider.collapsed {
  width: 64px;
  padding: 14px 8px 12px;
}

/* ---------- 窄窗口抽屉导航（<1024） ---------- */
.sider-fab,
.sider-backdrop,
.sider-drawer-close {
  display: none;
}

@media (max-width: 1023px) {
  .sider-fab {
    position: fixed;
    left: 10px;
    top: 9px;
    z-index: 70;
    width: 32px;
    height: 32px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--fm-border);
    border-radius: 8px;
    background: var(--fm-surface);
    color: var(--fm-text-2);
    box-shadow: var(--fm-shadow-sm);
    cursor: pointer;
  }

  .sider-backdrop {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: block;
    background: rgba(15, 23, 42, 0.38);
  }

  .sider.drawer {
    position: fixed;
    left: 0;
    top: 0;
    bottom: 0;
    z-index: 90;
    width: 244px;
    padding: 14px 10px 12px;
    transform: translateX(-100%);
    transition: transform 0.18s ease;
    box-shadow: var(--fm-shadow-lg);
  }

  .sider.drawer.drawer-open {
    transform: translateX(0);
  }

  .sider-drawer-close {
    position: absolute;
    right: 8px;
    top: 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--fm-sidebar-text);
    cursor: pointer;
  }

  .sider-drawer-close:hover {
    background: var(--fm-sidebar-hover);
  }

  .main {
    width: 100%;
  }
}

.brand {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 2px 6px 16px;
  user-select: none;
}

.sider.collapsed .brand {
  justify-content: center;
  padding: 2px 0 14px;
}

.sider.collapsed .brand-text {
  display: none;
}

.brand-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

/* 品牌区在深色侧栏上，必须用侧栏自己的文字色阶 */
.brand-name {
  color: var(--fm-sidebar-text);
  font-weight: 700;
  font-size: 14.5px;
  letter-spacing: 0.2px;
  background: linear-gradient(
    120deg,
    var(--fm-sidebar-text) 30%,
    var(--fm-sidebar-active-text) 100%
  );
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}

.brand-sub {
  font-size: 10px;
  color: var(--fm-sidebar-icon);
  letter-spacing: 0.4px;
  margin-top: 1px;
}

.nav {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
}

/* ---------- 全局返回 ---------- */
.nav-back {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 34px;
  margin: 0 0 14px;
  padding: 0 10px 0 7px;
  border: 1px solid color-mix(in srgb, var(--fm-primary) 26%, transparent);
  border-radius: 10px;
  background: linear-gradient(
    135deg,
    color-mix(in srgb, var(--fm-primary) 14%, var(--fm-surface)),
    color-mix(in srgb, var(--fm-primary) 6%, var(--fm-surface))
  );
  color: var(--fm-text);
  font-size: 12.5px;
  text-align: left;
  cursor: pointer;
  box-shadow: 0 1px 2px color-mix(in srgb, var(--fm-primary) 12%, transparent);
  transition: background 0.16s ease, border-color 0.16s ease, color 0.16s ease,
    box-shadow 0.16s ease;
}

/* 实心主色箭头块：侧栏里唯一的实心色块，一眼能看到 */
.nav-back-badge {
  display: grid;
  place-items: center;
  width: 20px;
  height: 20px;
  flex: none;
  border-radius: 7px;
  color: var(--fm-on-accent);
  background: linear-gradient(135deg, var(--fm-primary), var(--fm-primary-dark));
  box-shadow: 0 1px 3px color-mix(in srgb, var(--fm-primary) 42%, transparent);
  transition: transform 0.16s ease, box-shadow 0.16s ease;
}

.nav-back:hover:not(.disabled) {
  border-color: color-mix(in srgb, var(--fm-primary) 55%, transparent);
  background: linear-gradient(
    135deg,
    color-mix(in srgb, var(--fm-primary) 21%, var(--fm-surface)),
    color-mix(in srgb, var(--fm-primary) 11%, var(--fm-surface))
  );
  box-shadow: 0 2px 6px color-mix(in srgb, var(--fm-primary) 18%, transparent);
}

.nav-back:hover:not(.disabled) .nav-back-badge {
  transform: translateX(-2px);
  box-shadow: 0 2px 6px color-mix(in srgb, var(--fm-primary) 55%, transparent);
}

.nav-back:active:not(.disabled) {
  transform: translateY(1px);
}

.nav-back:focus-visible {
  outline: 2px solid color-mix(in srgb, var(--fm-primary) 45%, transparent);
  outline-offset: 1px;
}

.nav-back.disabled {
  opacity: 0.62;
  background: transparent;
  border-style: dashed;
  box-shadow: none;
  cursor: default;
}

.nav-back.disabled .nav-back-badge {
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
  box-shadow: none;
}

.nav-back-icon {
  font-size: 11px;
  flex-shrink: 0;
}

.nav-back-text {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  overflow: hidden;
}

.nav-back-label {
  flex-shrink: 0;
  font-weight: 600;
  color: var(--fm-primary);
}

.nav-back-target {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  color: var(--fm-muted);
}

.nav-back:hover:not(.disabled) .nav-back-target {
  color: color-mix(in srgb, var(--fm-primary) 78%, var(--fm-muted));
}

.sider.collapsed .nav-back {
  width: 34px;
  height: 34px;
  margin: 0 auto 12px;
  padding: 0;
  justify-content: center;
  gap: 0;
}

.sider.collapsed .nav-back-badge {
  width: 22px;
  height: 22px;
  border-radius: 8px;
}

.sider.collapsed .nav-back-text {
  display: none;
}

.sider.collapsed .nav-back-icon {
  font-size: 12px;
}

.nav-section {
  margin-bottom: 10px;
}

.nav-label {
  padding: 0 8px 5px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 1px;
  text-transform: uppercase;
  color: var(--fm-sidebar-icon);
}

.nav-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 6px 8px;
  margin-bottom: 2px;
  border-radius: 8px;
  color: var(--fm-sidebar-text);
  text-decoration: none;
  transition: background 0.16s, color 0.16s;
}

/* 侧栏是深色锚点：悬停只能换侧栏自己的色阶，不能落到正文色上 */
.nav-item:hover {
  background: var(--fm-sidebar-hover);
}

.nav-item.active {
  background: var(--fm-sidebar-active);
  color: var(--fm-sidebar-active-text);
}

.nav-item.active::before {
  content: '';
  position: absolute;
  left: -10px;
  top: 7px;
  bottom: 7px;
  width: 3px;
  border-radius: 3px;
  background: linear-gradient(180deg, var(--fm-primary), color-mix(in srgb, var(--fm-primary) 55%, #ffffff));
}

.nav-icon {
  width: 27px;
  height: 27px;
  flex-shrink: 0;
  border-radius: 6px;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 14px;
  color: var(--fm-sidebar-text);
  background: transparent;
  transition: color 0.16s ease, background 0.16s ease;
}

.nav-item:hover .nav-icon {
  color: var(--fm-sidebar-active-text);
  background: color-mix(in srgb, var(--fm-primary) 10%, transparent);
}

.nav-item.active .nav-icon {
  color: var(--fm-primary);
  background: color-mix(in srgb, var(--fm-primary) 9%, transparent);
}

.nav-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.nav-name {
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.nav-item.active .nav-name {
  font-weight: 600;
}

.nav-hint {
  font-size: 10px;
  color: #64748b;
}

.nav-badge {
  margin-left: auto;
  min-width: 16px;
  height: 16px;
  padding: 0 4px;
  border-radius: 8px;
  background: var(--fm-danger);
  color: var(--fm-on-accent);
  font-size: 9px;
  line-height: 16px;
  text-align: center;
  flex-shrink: 0;
}

.sider.collapsed .nav-badge {
  display: none;
}

.nav-live {
  margin-left: auto;
  width: 7px;
  height: 7px;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--fm-primary);
  animation: nav-live-pulse 1.4s ease-in-out infinite;
}

.sider.collapsed .nav-live {
  position: absolute;
  top: 6px;
  right: 6px;
  margin-left: 0;
}

@keyframes nav-live-pulse {
  0%,
  100% {
    opacity: 0.4;
    transform: scale(0.85);
  }
  50% {
    opacity: 1;
    transform: scale(1.1);
  }
}

.nav-item.active .nav-hint {
  color: #94a3b8;
}

.nav-indicator {
  display: none;
}

/* ---------- 折叠态 ---------- */
.sider.collapsed .nav-label {
  display: none;
}

.sider.collapsed .nav-section {
  margin-bottom: 4px;
}

.sider.collapsed .nav-item {
  justify-content: center;
  gap: 0;
  padding: 5px 0;
  margin-bottom: 3px;
}

.sider.collapsed .nav-item.active::before {
  left: -8px;
}

.sider.collapsed .nav-text {
  display: none;
}

.sider.collapsed .nav-icon {
  width: 30px;
  height: 28px;
  font-size: 15px;
  transition: transform 0.18s ease, color 0.16s ease, background 0.16s ease;
}

/* 折叠态悬停放大图标，配合右侧 tooltip 露出名称，接近 Dock 的反馈 */
.sider.collapsed .nav-item:hover .nav-icon {
  transform: scale(1.22);
}

/* ---------- 缩放控制：默认不占位置 ----------
   参考 Postman（View → Zoom）与 Apifox（快捷键 / 设置页）：两者都没有常驻加减按钮。
   这里只在缩放不是 100% 时，于「收起」同一行左侧显示一个百分比徽标，
   点一下直接回到 100%，随后自己消失；任意档位在设置页用滑块调。 */
.foot-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.zoom-chip {
  height: 20px;
  padding: 0 6px;
  border: none;
  border-radius: 5px;
  background: transparent;
  color: var(--fm-primary);
  font-size: 10.5px;
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  line-height: 20px;
  cursor: pointer;
  transition: color 0.15s ease, background 0.15s ease;
}

.zoom-chip:hover {
  background: var(--fm-surface-alt);
}

.sider.collapsed .foot-row {
  flex-direction: column;
  align-items: center;
  gap: 8px;
}

.sider.collapsed .zoom-chip {
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

/* ---------- 缩放提示浮层：只在 ⌘± 时短暂出现 ---------- */
.zoom-notice {
  position: fixed;
  right: 26px;
  bottom: 100px;
  z-index: 2000;
  padding: 8px 16px;
  border-radius: 10px;
  background: rgba(15, 23, 42, 0.88);
  color: var(--fm-on-accent);
  font-size: 13px;
  font-weight: 600;
  letter-spacing: 0.4px;
  font-variant-numeric: tabular-nums;
  pointer-events: none;
  box-shadow: var(--fm-shadow-float);
}

.zoom-fade-enter-active,
.zoom-fade-leave-active {
  transition: opacity 0.18s ease, transform 0.18s ease;
}

.zoom-fade-enter-from,
.zoom-fade-leave-to {
  opacity: 0;
  transform: translateY(6px);
}

/* ---------- 侧栏底部：收起按钮 / 本地说明 / 版本号 ---------- */
.sider-foot {
  flex-shrink: 0;
  padding-top: 8px;
  border-top: 1px solid var(--fm-border);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.sider-toggle {
  display: flex;
  align-items: center;
  gap: 7px;
  flex: 1;
  min-width: 0;
  height: 28px;
  padding: 0 8px;
  border: 1px solid transparent;
  border-radius: 7px;
  background: transparent;
  color: var(--fm-sidebar-text);
  font-size: 11.5px;
  cursor: pointer;
  transition: color 0.15s ease, background 0.15s ease;
}

.sider-toggle:hover {
  background: var(--fm-sidebar-hover);
  color: var(--fm-sidebar-active-text);
}

.sider.collapsed .sider-toggle {
  flex: none;
  justify-content: center;
  width: 30px;
  padding: 0;
  margin: 0 auto;
}

.local-card {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 10px;
  border-radius: 8px;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  overflow: hidden;
}

.local-icon {
  color: var(--fm-success);
  font-size: 15px;
  flex-shrink: 0;
}

.local-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text-2);
  line-height: 1.3;
}

.local-desc {
  font-size: 10px;
  color: var(--fm-muted);
  line-height: 1.3;
}

.version {
  font-size: 10px;
  color: var(--fm-muted);
  text-align: center;
  letter-spacing: 0.3px;
}

/* 折叠态只有 64px 宽：文字放不下，只留居中的盾牌图标；
   「缩放百分比」必须留着——那是界面被误缩放后唯一的可见恢复入口。 */
.sider.collapsed .local-card {
  justify-content: center;
  padding: 8px;
}

.sider.collapsed .local-title,
.sider.collapsed .local-desc,
.sider.collapsed .version {
  display: none;
}

/* ---------- 主内容区 ---------- */
.main {
  flex: 1;
  min-width: 0;
  height: 100%;
  overflow: auto;
  background: var(--fm-bg);
}

/* ---------- 命令面板 ---------- */
.palette {
  margin: -8px -8px 0;
}

.palette-search {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--fm-border);
}

.palette-icon {
  color: var(--fm-muted);
  font-size: 14px;
}

.palette-input {
  flex: 1;
  border: none;
  outline: none;
  background: transparent;
  color: var(--fm-text);
  font-size: 14px;
}

.palette-kbd {
  padding: 2px 6px;
  border: 1px solid var(--fm-border);
  border-radius: 4px;
  font-size: 10px;
  color: var(--fm-muted);
}

.palette-list {
  max-height: 380px;
  overflow: auto;
  padding: 6px;
}

.palette-group {
  padding: 8px 10px 4px;
  font-size: 10px;
  letter-spacing: 0.4px;
  color: var(--fm-muted);
}

.palette-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 8px 10px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--fm-text-2);
  font-size: 13px;
  text-align: left;
  cursor: pointer;
}

.palette-item.active {
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
}

.palette-label {
  flex-shrink: 0;
  font-weight: 500;
}

.palette-hint {
  flex: 1;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font-size: 11px;
  color: var(--fm-muted);
}

.palette-enter {
  font-size: 11px;
  color: var(--fm-primary);
}

.palette-empty {
  padding: 22px;
  text-align: center;
  font-size: 12px;
  color: var(--fm-muted);
}
</style>
