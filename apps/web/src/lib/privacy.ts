/** Shapes and small helpers for the privacy pages. The contract is docs/API.md. */
import { ApiError } from './api'
export type Place = { code: string; name: string; request_days: number; checked: boolean; note: string }
export type RuleKind = { object_type: string; label: string; counts_from: string[]; actions: string[] }
export type Found = { found: boolean; email: string | null; names: string[]; member: boolean; restricted: boolean; do_not_contact: boolean; notes: string[]; tables: { table: string; label: string; about: number; linked: number; mentions: number; sample: { id: string; title: string | null; url: string }[] }[] }
export type Report = { goes: { what: string; how: string; count: number }[]; stays: { what: string; count: number; why: string; until: string | null }[]; notes: string[] }
export type Clock = { place: string; name: string; who: 'authority' | 'people'; due: string | null; state: string; text: string; checked: boolean }

export const KINDS: { value: string; label: string; hint: string }[] = [
  { value: 'access', label: 'See my data', hint: 'A copy of everything held about you' },
  { value: 'rectify', label: 'Correct my data', hint: 'Say what is wrong and what it should be' },
  { value: 'erase', label: 'Erase my data', hint: 'Some records may have to stay, such as invoices' },
  { value: 'restrict', label: 'Stop using my data', hint: 'It is kept, but not used or changed' },
  { value: 'object', label: 'Stop sending me messages', hint: 'Apart from those about something you take part in' },
  { value: 'withdraw', label: 'Take back my consent', hint: 'For anything you agreed to earlier' },
  { value: 'portability', label: 'Take my data elsewhere', hint: 'A file other programs can read' },
]
export const kindLabel = (k: string) => KINDS.find((x) => x.value === (k === 'export' ? 'access' : k))?.label ?? k
/** What the button does, in the words of whoever answers. */
export const ANSWER: Record<string, { action: string; what: string }> = {
  access: { action: 'Release the copy', what: 'They get a link by email and can download their data for 30 days, after entering a code sent to the same address.' },
  export: { action: 'Release the copy', what: 'They get a link by email and can download their data for 30 days, after entering a code sent to the same address.' },
  portability: { action: 'Release the copy', what: 'They get a link by email and can download their data for 30 days, after entering a code sent to the same address.' },
  erase: { action: 'Erase for good', what: 'This is what happens. It can’t be undone.' },
  restrict: { action: 'Stop using their data', what: 'Their records stay as they are. Nobody can change them, automations skip them and no messages go out, until you lift it.' },
  object: { action: 'Stop messages', what: 'Their address goes on the do-not-contact list. They still get messages about something they take part in, such as an invoice.' },
  withdraw: { action: 'Stop messages', what: 'Their consent is taken back and their address goes on the do-not-contact list.' },
  rectify: { action: 'It is corrected', what: 'Correct the record first, then tell them what you changed.' },
}

/** Whole days from one local date to another. */
export function daysUntil(due: string, today: Date = new Date()) { const [y, m, d] = due.slice(0, 10).split('-').map(Number) as [number, number, number]; return Math.round((Date.UTC(y, m - 1, d) - Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())) / 86_400_000) }
export function dueText(due: string, today?: Date) { const n = daysUntil(due, today); return n === 0 ? 'Due today' : n === 1 ? 'Due tomorrow' : n > 0 ? `${n} days left` : n === -1 ? '1 day late' : `${-n} days late` }
/** Time left on a deadline that counts in hours. */
export function clockText(due: string, now = Date.now()) {
  const ms = new Date(due).getTime() - now, h = Math.floor(Math.abs(ms) / 3_600_000), t = h >= 96 ? `${Math.floor(h / 24)} days` : h >= 1 ? `${h} hour${h === 1 ? '' : 's'}` : `${Math.floor(Math.abs(ms) / 60_000)} minutes`
  return ms >= 0 ? `${t} left` : `${t} late`
}
const UUID = /[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}/i, OWN: Record<string, string> = { documents: 'documents', projects: 'projects', companies: 'companies', docs: 'docs', agreements: 'agreements' }
/** Kind and id from the address of a record in this app, or null. */
export function recordFromLink(link: string): { object_type: string; object_id: string } | null {
  let u: URL; try { u = new URL(link.trim(), 'http://x') } catch { return null }
  const [a, b, c] = u.pathname.split('/').filter(Boolean), item = u.searchParams.get('item')
  if (a === 'boards') { const id = item ?? b; return id && UUID.test(id) ? { object_type: item ? 'items' : 'boards', object_id: id } : null }
  if (a === 'r' && b && c && UUID.test(c)) return { object_type: b, object_id: c }
  return a && OWN[a] && b && UUID.test(b) ? { object_type: OWN[a], object_id: b } : null
}
/** Posts and saves the answer as a file, so a refusal can be shown on the page. */
export async function download(path: string, body: unknown, name: string) {
  const r = await fetch(`/api/v1${path}`, { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json', 'x-keystead': '1' }, body: JSON.stringify(body) }).catch(() => { throw new ApiError(0, 'offline', "Can't reach the server. Check your connection and try again.") })
  if (!r.ok) { const e = (await r.json().catch(() => null))?.error; throw new ApiError(r.status, e?.code ?? 'error', e?.message ?? `The download failed (${r.status})`, e?.field) }
  const url = URL.createObjectURL(await r.blob()), a = document.createElement('a'); a.href = url; a.download = name; a.click(); setTimeout(() => URL.revokeObjectURL(url), 10_000)
}
