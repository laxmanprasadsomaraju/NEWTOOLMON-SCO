import { ApiError } from './api'

export type ExportAsk = { what: 'dashboard' | 'report' | 'draft'; id?: string; name?: string; type?: string; settings?: object; filters?: object; widgets?: string[] }
export type ExportHow = { format: 'pdf' | 'xlsx' | 'csv' | 'png' | 'svg'; paper?: 'a4' | 'letter'; orientation?: 'auto' | 'portrait' | 'landscape'; theme?: 'light' | 'dark' }
/** Has the engine make the file and hands it to the person. */
export async function exportFile(b: ExportAsk & ExportHow) {
  const r = await fetch('/api/v1/exports', { method: 'POST', credentials: 'same-origin', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify(b) }).catch(() => { throw new ApiError(0, 'offline', "Can't reach the server. Check your connection and try again.") })
  await hand(r, `export.${b.format}`)
}
/** A file the engine makes on the spot. Fetched rather than linked, so a refusal is explained instead of replacing the page. */
export async function download(path: string, name = 'file') { await hand(await fetch(`/api/v1${path}`, { credentials: 'same-origin', headers: { 'x-keystead': '1' } }).catch(() => { throw new ApiError(0, 'offline', "Can't reach the server. Check your connection and try again.") }), name) }
async function hand(r: Response, fallback: string) {
  if (!r.ok) { const e = ((await r.json().catch(() => null)) as { error?: { code: string; message: string } } | null)?.error; throw new ApiError(r.status, e?.code ?? 'error', e?.message ?? 'The file couldn’t be made') }
  const name = /filename\*=UTF-8''([^;]+)/.exec(r.headers.get('content-disposition') ?? '')?.[1], url = URL.createObjectURL(await r.blob())
  Object.assign(document.createElement('a'), { href: url, download: name ? decodeURIComponent(name) : fallback }).click(); setTimeout(() => URL.revokeObjectURL(url), 10_000)
}
