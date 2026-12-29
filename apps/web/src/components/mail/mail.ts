import { useQuery } from '@tanstack/react-query'
import { api, type Row } from '@/lib/api'
import { leave } from '@/lib/sso'
export type Person = { name: string; address: string }
export type Letter = { id: string; mailbox: string; subject: string; from: Person; to: Person[]; cc: Person[]; at: string | null; snippet: string; attachments: string[]; text?: string; sent: boolean; activity_id: string | null }
export type About = { company_id?: string; contact_id?: string; deal_id?: string }
export const NAMES: Record<string, string> = { google: 'Google', microsoft: 'Microsoft' }
export const MAIL: Record<string, string> = { google: 'Gmail', microsoft: 'Outlook' }
export const useMailboxes = () => useQuery({ queryKey: ['mailboxes'], staleTime: 60_000, queryFn: () => api.get<{ data: Row[]; available: string[] }>('/mailboxes') })
/** Off to the provider, and back to this page afterwards. */
export const connect = (provider: string, next?: string) => leave('/mailboxes/connect', { provider, next })
/** Why it didn't work, from the word the server puts in the address. Nothing else from there is ever shown. */
const WHY: Record<string, string> = {
  expired: 'That took too long or was already used. Start again.', browser: 'This was started in another browser or by somebody else. Start again here.', refused: 'You cancelled it at the provider. Nothing is connected.',
  incomplete: 'Something was left out: when the provider asks, keep every box ticked. Reading, writing and contacts are all needed.', provider: "The provider didn't complete it. Try again; if it keeps happening, ask your administrator to check the settings below.",
}
export const problem = (code?: string | null) => (!code || code === 'connected' ? null : WHY[code] ?? 'That didn’t work. Try again.')
export const nameOf = (p: Person) => p.name || p.address
/** "a@x.org, b@y.org; c@z.org" → addresses. */
export const addresses = (s: string) => [...new Set(s.split(/[\s,;]+/).map((x) => x.trim().toLowerCase()).filter(Boolean))]
/** Who an answer goes to: whoever wrote, or the people one wrote to oneself. */
export const answerTo = (l: Letter) => (l.sent ? l.to : [l.from]).map((p) => p.address)
/** Pages of several mailboxes in one list, newest first, each mail once. */
export function together(pages: Letter[][]) { const seen = new Set<string>(); return pages.flat().filter((l) => { const k = `${l.mailbox}/${l.id}`; return !seen.has(k) && seen.add(k) }).sort((a, b) => (b.at ?? '').localeCompare(a.at ?? '')) }
