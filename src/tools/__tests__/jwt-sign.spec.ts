import { describe, expect, it, vi } from 'vitest'
import { signJwt } from '../crypto'

vi.mock('@/api', () => ({
  toolHmac: vi.fn(async (text: string, key: string, algorithm: string) => {
    const encoder = new TextEncoder()
    const digestName = algorithm === 'sha512' ? 'SHA-512' : 'SHA-256'
    const cryptoKey = await crypto.subtle.importKey(
      'raw',
      encoder.encode(key),
      { name: 'HMAC', hash: digestName },
      false,
      ['sign'],
    )
    const signature = new Uint8Array(await crypto.subtle.sign('HMAC', cryptoKey, encoder.encode(text)))
    return Array.from(signature, (byte) => byte.toString(16).padStart(2, '0')).join('')
  }),
}))

function payloadOf(token: string): Record<string, unknown> {
  const part = token.split('.')[1]
  return JSON.parse(Buffer.from(part, 'base64url').toString()) as Record<string, unknown>
}

describe('JWT 签名', () => {
  it('未指定 exp 时按有效期补全', async () => {
    const before = Math.floor(Date.now() / 1000)
    const token = await signJwt('{"sub":"1001"}', 'secret-key', 'HS256', 30)
    const payload = payloadOf(token)
    expect(payload.sub).toBe('1001')
    expect(Number(payload.iat)).toBeGreaterThanOrEqual(before)
    expect(Number(payload.exp)).toBeGreaterThanOrEqual(before + 1790)
    expect(token.split('.')).toHaveLength(3)
  })

  it('显式指定 exp 时保留原值不被有效期覆盖', async () => {
    const token = await signJwt('{"sub":"1001","exp":1234567890}', 'secret-key', 'HS512', 60)
    expect(payloadOf(token).exp).toBe(1234567890)
  })

  it('Payload 非法时给出清晰错误', async () => {
    await expect(signJwt('[1,2]', 'k')).rejects.toThrow('JSON 对象')
    await expect(signJwt('{"a":1}', '')).rejects.toThrow('签名密钥')
  })
})
