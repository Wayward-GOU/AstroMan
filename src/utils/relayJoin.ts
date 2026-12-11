/** relay 加入串：主控生成、施压机解析。 */

export const RELAY_JOIN_DEFAULT_TUNNEL_PORT = 8443

export interface RelayJoinInfo {
  url: string
  orgId: string
  ticket: string
  fingerprint: string
  tunnelPort: number
}

export type RelayJoinParseResult =
  | { ok: true; value: RelayJoinInfo }
  | { ok: false; error: string }

/** 生成 `astroman://relay?url=...&org=...&ticket=...&tunnel=...&fp=...` */
export function buildRelayJoin(info: RelayJoinInfo): string {
  const tunnel = Number(info.tunnelPort) || RELAY_JOIN_DEFAULT_TUNNEL_PORT
  const parts = [
    `url=${encodeURIComponent(info.url.trim())}`,
    `org=${encodeURIComponent(info.orgId.trim())}`,
    `ticket=${encodeURIComponent(info.ticket.trim())}`,
    `tunnel=${tunnel}`,
  ]
  const fingerprint = info.fingerprint.trim()
  if (fingerprint) parts.push(`fp=${encodeURIComponent(fingerprint)}`)
  return `astroman://relay?${parts.join('&')}`
}

/** 解析加入串；字段缺失或协议不符时返回可读错误。 */
export function parseRelayJoin(text: string): RelayJoinParseResult {
  const raw = text.trim()
  if (!raw) return { ok: false, error: '加入串不能为空' }
  let url: URL
  try {
    url = new URL(raw)
  } catch {
    return { ok: false, error: '加入串格式不正确' }
  }
  if (url.protocol !== 'astroman:') {
    return { ok: false, error: '加入串应以 astroman://relay? 开头' }
  }
  const params = url.searchParams
  const relayUrl = (params.get('url') ?? '').trim()
  const orgId = (params.get('org') ?? '').trim()
  const ticket = (params.get('ticket') ?? '').trim()
  if (!relayUrl || !orgId || !ticket) {
    return { ok: false, error: '加入串缺少中转地址、组织或票据' }
  }
  const rawTunnel = Number(params.get('tunnel') ?? 0)
  const tunnelPort =
    Number.isInteger(rawTunnel) && rawTunnel > 0 && rawTunnel < 65536
      ? rawTunnel
      : RELAY_JOIN_DEFAULT_TUNNEL_PORT
  return {
    ok: true,
    value: {
      url: relayUrl,
      orgId,
      ticket,
      fingerprint: (params.get('fp') ?? '').trim(),
      tunnelPort,
    },
  }
}
