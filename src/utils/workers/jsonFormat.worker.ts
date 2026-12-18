import { formatJsonText } from '../formatJsonCore'

const ctx = self as unknown as {
  postMessage: (data: unknown) => void
  onmessage: ((event: MessageEvent) => void) | null
}

ctx.onmessage = (event: MessageEvent) => {
  const data = event.data as { id?: number; text?: string }
  if (typeof data?.id !== 'number') return
  try {
    const result = formatJsonText(data.text ?? '')
    ctx.postMessage({
      id: data.id,
      ok: true,
      result: result.text,
      repairs: result.repairs,
    })
  } catch (error) {
    ctx.postMessage({
      id: data.id,
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    })
  }
}

export {}
