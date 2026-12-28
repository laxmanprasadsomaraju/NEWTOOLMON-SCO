/** Typed client for the engine. The contract is docs/API.md. */
export class ApiError extends Error { constructor(public status: number, public code: string, message: string, public field?: string) { super(message) } }

/** When somebody last did something here. A page left open keeps asking for news; that shouldn't keep them signed in. */
let active = Date.now(); if (typeof window !== 'undefined') for (const e of ['pointerdown', 'keydown', 'wheel', 'touchstart']) window.addEventListener(e, () => { active = Date.now() }, { passive: true, capture: true })
const idle = (): Record<string, string> => (Date.now() - active > 60_000 ? { 'x-keystead-idle': '1' } : {})

/** Money and mail must not happen twice because an answer got lost or somebody clicked again. The same request carries the same key until it was answered; the engine then gives its first answer again. */
const ONCE = /^\/(documents\/[^/]+\/(payments|send|remind|convert|credit|create-project)|invoices\/(ready|from-work)|r\/payments)$/, asked = new Map<string, string>()
export function once(method: string, path: string, body: unknown) { if (method !== 'POST' || !ONCE.test(path)) return undefined; const what = `${path} ${JSON.stringify(body)}`, key = asked.get(what) ?? crypto.randomUUID(); asked.set(what, key); return { key, answered: () => asked.delete(what) } }

async function call<T>(method: string, path: string, body?: unknown, headers?: Record<string, string>): Promise<T> {
  const form = body instanceof FormData, single = once(method, path, body)
  const res = await fetch(`/api/v1${path}`, { method, credentials: 'same-origin', headers: { 'x-keystead': '1', ...idle(), ...(body !== undefined && !form ? { 'content-type': 'application/json' } : {}), ...(single && { 'idempotency-key': single.key }), ...headers }, body: body === undefined ? undefined : form ? body : JSON.stringify(body) })
    .catch(() => { throw new ApiError(0, 'offline', "Can't reach the server. Check your connection and try again.") })
  // A gateway that gave up says nothing about whether it happened.
  if (res.status < 502) single?.answered()
  if (res.status === 204) return undefined as T
  const text = await res.text()
  let json: unknown; try { json = text ? JSON.parse(text) : undefined } catch { json = undefined }
  if (!res.ok) { const e = (json as { error?: { code: string; message: string; field?: string } })?.error; throw new ApiError(res.status, e?.code ?? 'error', e?.message ?? `The server returned an error (${res.status})`, e?.field ?? undefined) }
  return json as T
}
export const api = {
  get: <T>(p: string) => call<T>('GET', p), post: <T>(p: string, b?: unknown) => call<T>('POST', p, b), patch: <T>(p: string, b: unknown, h?: Record<string, string>) => call<T>('PATCH', p, b, h),
  put: <T>(p: string, b?: unknown, h?: Record<string, string>) => call<T>('PUT', p, b, h), del: <T = void>(p: string, b?: unknown) => call<T>('DELETE', p, b),
}
/** Query string from an object; skips empty values and JSON-encodes objects such as filters. */
export function qs(o: Record<string, unknown>) {
  const p = new URLSearchParams()
  for (const [k, v] of Object.entries(o)) if (v !== undefined && v !== null && v !== '') p.set(k, typeof v === 'object' ? JSON.stringify(v) : String(v))
  const s = p.toString(); return s ? `?${s}` : ''
}
export type Op = 'eq' | 'ne' | 'gt' | 'gte' | 'lt' | 'lte' | 'contains' | 'not_contains' | 'starts_with' | 'in' | 'not_in' | 'empty' | 'not_empty' | 'between' | 'within'
export type Filter = { and: Filter[] } | { or: Filter[] } | { not: Filter } | { field: string; op: Op; value?: unknown } | Record<string, never>
export type Row = Record<string, any> & { id: string; _labels?: Record<string, string>; custom?: Record<string, unknown> } // eslint-disable-line @typescript-eslint/no-explicit-any
export type Page<T = Row> = { data: T[]; total: number }
