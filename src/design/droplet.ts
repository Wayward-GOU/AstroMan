/**
 * 水滴飞行轨迹：跨区域操作（侧栏导航、工作台 KPI、发送请求等）的反馈动效。
 * 纯 DOM + requestAnimationFrame 实现，不引第三方动画库，WebView2 / WKWebView 通用。
 * 系统减弱动效、html[data-motion='off']、非玻璃主题时直接跳过。
 */

interface Point {
  x: number
  y: number
}

function centerOf(target: Element | DOMRect): Point | null {
  const rect = target instanceof Element ? target.getBoundingClientRect() : target
  if (!rect || (rect.width === 0 && rect.height === 0)) return null
  return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
}

function motionAllowed(): boolean {
  const root = document.documentElement
  if (root.dataset.motion === 'off') return false
  // 非玻璃主题不做额外装饰动效，保持其它主题的克制风格
  if (root.dataset.glass !== '1') return false
  try {
    return !window.matchMedia('(prefers-reduced-motion: reduce)').matches
  } catch {
    return true
  }
}

/**
 * 从 from 飞到 to 的水滴。
 * @param from 起点元素或矩形
 * @param to 终点元素或矩形
 * @param opts.duration 飞行时长（ms），默认 460
 */
export function flyDroplet(
  from: Element | DOMRect | null | undefined,
  to: Element | DOMRect | null | undefined,
  opts: { duration?: number } = {},
): void {
  if (!from || !to || !motionAllowed()) return
  const start = centerOf(from)
  const end = centerOf(to)
  if (!start || !end) return

  const duration = opts.duration ?? 460
  const dx = end.x - start.x
  const dy = end.y - start.y
  const dist = Math.hypot(dx, dy)
  if (dist < 24) return

  // 抛物线控制点：抬到两点中点的上方，形成水滴抛飞弧线
  const lift = Math.min(220, 48 + dist * 0.22)
  const ctrl = { x: start.x + dx / 2, y: Math.min(start.y, end.y) - lift }

  const orb = document.createElement('div')
  orb.className = 'droplet-orb'
  orb.style.left = '0px'
  orb.style.top = '0px'
  document.body.appendChild(orb)

  let rippleTimer = 0

  const t0 = performance.now()
  const tick = (now: number) => {
    const t = Math.min(1, (now - t0) / duration)
    // 缓动：起步即飞、末端轻落
    const e = t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2
    const inv = 1 - e
    const x = inv * inv * start.x + 2 * inv * e * ctrl.x + e * e * end.x
    const y = inv * inv * start.y + 2 * inv * e * ctrl.y + e * e * end.y
    // 下坠阶段沿速度方向拉长，模拟水滴张力
    const vy = 2 * inv * (ctrl.y - start.y) + 2 * e * (end.y - ctrl.y)
    const stretch = Math.max(1, Math.min(1.5, 1 + Math.abs(vy) / 1400))
    const squish = 1 / Math.sqrt(stretch)
    const angle = Math.atan2(vy, dx * 0.4) * 0.18
    orb.style.transform = `translate3d(${x}px, ${y}px, 0) rotate(${angle}rad) scale(${squish}, ${stretch})`
    orb.style.opacity = t < 0.08 ? String(t / 0.08) : t > 0.88 ? String((1 - t) / 0.12) : '1'
    if (t < 1) {
      requestAnimationFrame(tick)
    } else {
      orb.remove()
      spawnRipple(end.x, end.y)
    }
  }
  requestAnimationFrame(tick)

  // 兜底：标签页切后台时 rAF 停摆，2 秒后强制清理，避免残留元素
  rippleTimer = window.setTimeout(() => {
    if (orb.isConnected) orb.remove()
  }, duration + 1500)
  // 标记不参与清理计时器的取消（仅防 lint 未使用）
  void rippleTimer
}

function spawnRipple(x: number, y: number): void {
  const ring = document.createElement('div')
  ring.className = 'droplet-ripple'
  ring.style.left = `${x}px`
  ring.style.top = `${y}px`
  document.body.appendChild(ring)
  window.setTimeout(() => ring.remove(), 520)
}

/** 取触发事件的当前元素作为起点，终点取选择器命中的第一个元素 */
export function flyDropletFromEvent(
  event: Event,
  targetSelector: string,
  opts?: { duration?: number },
): void {
  const source = event.currentTarget instanceof Element ? event.currentTarget : null
  if (!source) return
  const target = document.querySelector(targetSelector)
  if (!target) return
  // 优先用按钮内部的图标/内容块作为起点，小水滴起点更贴近点击处
  const inner = source.querySelector<HTMLElement>('.nav-icon, .kpi-value') ?? source
  flyDroplet(inner, target, opts)
}