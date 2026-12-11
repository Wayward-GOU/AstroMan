import { describe, expect, it } from 'vitest'
import {
  buildRelayJoin,
  parseRelayJoin,
  RELAY_JOIN_DEFAULT_TUNNEL_PORT,
} from './relayJoin'

describe('relayJoin', () => {
  it('builds and parses a join string with fingerprint and tunnel port', () => {
    const text = buildRelayJoin({
      url: 'relay.example.com:443',
      orgId: 'org-123',
      ticket: 'abc+/=',
      fingerprint: 'AB:CD:EF',
      tunnelPort: 18544,
    })
    expect(text.startsWith('astroman://relay?')).toBe(true)
    const parsed = parseRelayJoin(text)
    expect(parsed.ok).toBe(true)
    if (!parsed.ok) return
    expect(parsed.value).toEqual({
      url: 'relay.example.com:443',
      orgId: 'org-123',
      ticket: 'abc+/=',
      fingerprint: 'AB:CD:EF',
      tunnelPort: 18544,
    })
  })

  it('defaults tunnel port and omits empty fingerprint', () => {
    const text = buildRelayJoin({
      url: 'relay.example.com',
      orgId: 'org-1',
      ticket: 'ticket',
      fingerprint: '   ',
      tunnelPort: 0,
    })
    expect(text).not.toContain('fp=')
    const parsed = parseRelayJoin(text)
    expect(parsed.ok).toBe(true)
    if (!parsed.ok) return
    expect(parsed.value.tunnelPort).toBe(RELAY_JOIN_DEFAULT_TUNNEL_PORT)
    expect(parsed.value.fingerprint).toBe('')
  })

  it('falls back to default tunnel port for invalid values', () => {
    const text = 'astroman://relay?url=relay.example.com&org=org-1&ticket=t&tunnel=abc'
    const parsed = parseRelayJoin(text)
    expect(parsed.ok).toBe(true)
    if (!parsed.ok) return
    expect(parsed.value.tunnelPort).toBe(RELAY_JOIN_DEFAULT_TUNNEL_PORT)

    const outOfRange = parseRelayJoin(
      'astroman://relay?url=relay.example.com&org=org-1&ticket=t&tunnel=70000',
    )
    expect(outOfRange.ok).toBe(true)
    if (!outOfRange.ok) return
    expect(outOfRange.value.tunnelPort).toBe(RELAY_JOIN_DEFAULT_TUNNEL_PORT)
  })

  it('rejects wrong scheme and missing fields', () => {
    const wrongScheme = parseRelayJoin('https://relay?url=a&org=b&ticket=c')
    expect(wrongScheme.ok).toBe(false)
    if (!wrongScheme.ok) expect(wrongScheme.error).toContain('astroman://')

    const missing = parseRelayJoin('astroman://relay?url=relay.example.com')
    expect(missing.ok).toBe(false)
    if (!missing.ok) expect(missing.error).toContain('缺少')

    const empty = parseRelayJoin('   ')
    expect(empty.ok).toBe(false)
  })

  it('decodes url-encoded values', () => {
    const text = buildRelayJoin({
      url: 'relay.example.com:443',
      orgId: 'org-1',
      ticket: 'a b&c=d',
      fingerprint: '',
      tunnelPort: 8443,
    })
    const parsed = parseRelayJoin(text)
    expect(parsed.ok).toBe(true)
    if (!parsed.ok) return
    expect(parsed.value.ticket).toBe('a b&c=d')
  })
})
