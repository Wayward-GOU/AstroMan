/**
 * 路由级 keep-alive 白名单：只缓存重交互 / 带运行现场的页面，
 * 列表、看板等轻量页面仍按需渲染，避免缓存堆积造成内存占用过高。
 *
 * 规则：
 * - 白名单里的页面组件必须通过 defineOptions({ name }) 声明与下面一致的组件名；
 * - 页面内需要监听路由参数变化的（requestId / reportId / projectId）必须自行 watch；
 * - 定时器、轮询、发现监听在 onDeactivated 暂停、onActivated 恢复；
 * - 缓存数量由 KEEP_ALIVE_MAX 控制，超出按 LRU 淘汰最久未访问的页面。
 */
export const KEEP_ALIVE_VIEWS = [
  'Dashboard',
  'Projects',
  'Project',
  'RequestEditor',
  'Environment',
  'StressTest',
  'Cluster',
  'Plans',
  'Automation',
  'Runner',
  'DataPools',
  'Capture',
  'Reports',
  'History',
  'Notes',
  'AiUsage',
  'AiToolLogs',
  'Settings',
  'Tools',
  'ReportDetail',
  'SystemMonitor',
] as const

export const KEEP_ALIVE_MAX = 24
