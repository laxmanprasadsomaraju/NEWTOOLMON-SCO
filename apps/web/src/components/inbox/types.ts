export type Note = { id: string; kind: string; title: string; body?: string | null; object_type?: string | null; object_id?: string | null; url?: string | null; read_at?: string | null; snoozed_until?: string | null; archived_at?: string | null; created_at: string; created_by?: string | null; /** how many times it said so, when repeats are one line */ count?: number; earlier?: { title: string; at: string }[] | null }
export type Tab = 'all' | 'unread' | 'mentions' | 'assigned' | 'snoozed' | 'archive' | 'approvals'
const asleep = (n: Note, now: number) => !!n.snoozed_until && Date.parse(n.snoozed_until) > now
/** The server may or may not have applied the tab already, so the rule lives here once. */
export function inTab(n: Note, tab: Tab, now = Date.now()): boolean {
  if (tab === 'archive') return !!n.archived_at
  if (n.archived_at) return false
  if (tab === 'snoozed') return asleep(n, now)
  if (asleep(n, now)) return false
  return tab === 'unread' ? !n.read_at : tab === 'mentions' ? /mention|repl/.test(n.kind) : tab === 'assigned' ? /assign/.test(n.kind) : true
}
/** "Later today" is only offered while it is still later today. */
export function snoozeTimes(now = new Date()): { label: string; until: Date }[] {
  const at = (days: number, h: number) => { const d = new Date(now); d.setDate(d.getDate() + days); d.setHours(h, 0, 0, 0); return d }
  const monday = ((8 - now.getDay()) % 7) || 7
  return [{ label: 'In an hour', until: new Date(now.getTime() + 3_600_000) }, ...(now.getHours() < 16 ? [{ label: 'This evening', until: at(0, 18) }] : []), { label: 'Tomorrow morning', until: at(1, 9) }, { label: 'Next Monday', until: at(monday, 9) }]
}
