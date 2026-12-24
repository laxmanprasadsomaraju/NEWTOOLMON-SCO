/** What colleagues see beside a name: a status someone set, or the approved time off that says it for them. */
export type Status = { kind: 'available' | 'busy' | 'focus' | 'away' | 'remote'; note?: string | null; until?: string | null }
export const STATUSES: { value: Status['kind']; label: string; color: string }[] = [
  { value: 'available', label: 'Available', color: '#30a46c' }, { value: 'focus', label: 'Do not disturb', color: '#e5484d' }, { value: 'busy', label: 'In a meeting', color: '#f5a524' }, { value: 'remote', label: 'Working from home', color: '#0091ff' }, { value: 'away', label: 'Away', color: '#8b8d98' },
]
export function statusOf(m: { status?: Status | null; away_until?: string | null }, now = Date.now()): { text: string; color: string } | null {
  if (m.away_until) return { text: `Away until ${new Date(`${m.away_until}T12:00:00`).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })}`, color: '#8b8d98' }
  const s = m.status, k = s && STATUSES.find((x) => x.value === s.kind); if (!s || !k || (s.until && Date.parse(s.until) < now)) return null
  return { text: s.note?.trim() ? `${k.label}: ${s.note.trim()}` : k.label, color: k.color }
}
/** The end of a chosen stretch, in the reader's own time. */
export function until(choice: string, now = new Date()): string | null {
  const d = new Date(now); if (choice === 'hour') d.setHours(d.getHours() + 1); else if (choice === 'today') d.setHours(23, 59, 0, 0); else if (choice === 'week') { d.setDate(d.getDate() + ((7 - d.getDay()) % 7)); d.setHours(23, 59, 0, 0) } else return null
  return d.toISOString()
}
