/** What agents are, as the engine describes them. It decides; these only show and send. */
export type Level = 'none' | 'view' | 'create' | 'change' | 'delete'
export type Say = 'no' | 'ask' | 'yes'
export type Rules = { areas: Record<string, Level>; acts: Record<string, Say>; tools: string[] | null; companies: string[]; projects: string[]; boards: string[]; daily_calls: number | null; daily_changes: number | null }
export type Words = { view: string[]; create: string[]; change: string[]; delete: string[]; hidden: string[]; alone: string[]; asks: string[]; never: string[] }
export type Named = { id: string; name: string }
export type Agent = { id: string; name: string; /** The person's own assistant inside the product: no key, nothing to connect. */ assistant?: boolean; description: string | null; color: string; template: string | null; rules: Rules; words: Words; lacks?: string[]; status: 'active' | 'paused' | 'ended' | 'expired'; expires_at: string | null; approver_id: string | null; approver_name: string | null; user_id: string; user_name: string; has_key: boolean; key_prefix: string | null; last_used_at: string | null; today: { calls: number; changes: number } | null; waiting: number; companies: Named[]; projects: Named[]; boards: Named[]; created_at: string }
export type Template = { key: string; name: string; about: string; expires_in_days: number | null; rules: Rules; words: Words; lacks: string[] }
export type Word = { key: string; name: string; about: string }
export type Gallery = { data: Template[]; areas: Word[]; acts: Word[] }
export type Sees = Record<string, { total: number; first: Named[] }>
export type Call = { id: number; at: string; what: string; method: string; path: string; outcome: 'ok' | 'failed' | 'refused' | 'asked'; status: number; note: string | null; request_id: string | null }
export type Change = { id: number; verb: string; object_type: string; title: string | null; url: string | null; created_at: string }
export type Calls = { data: Call[]; next_before: number | null; days: { day: string; calls: number; changes: number }[]; changes: Change[] }
export type Setup = { key: string; name: string; about: string; language: string; text: string }
export type Ask = { id: string; agent_id: string; agent_name: string; agent_color: string; user_id: string; user_name: string; title: string; preview: Line[]; acts: { key: string; label: string }[]; path: string; status: string; decided_by_name: string | null; decided_at: string | null; note: string | null; created_at: string; expires_at: string; repeat_the_call: boolean; can_decide?: boolean }
export type Line = { label: string; value?: unknown; from?: unknown; rows?: unknown[] }

export const LEVELS: { value: Level; label: string }[] = [{ value: 'none', label: "Can't see it" }, { value: 'view', label: 'Look' }, { value: 'create', label: 'Look and add' }, { value: 'change', label: 'Add and change' }, { value: 'delete', label: 'Everything, also delete' }]
export const SAYS: { value: Say; label: string }[] = [{ value: 'no', label: 'Never' }, { value: 'ask', label: 'Ask first' }, { value: 'yes', label: 'By itself' }]
export const blankRules: Rules = { areas: {}, acts: {}, tools: null, companies: [], projects: [], boards: [], daily_calls: 5000, daily_changes: 500 }
export const levelOf = (r: Rules, area: string): Level => r.areas[area] ?? 'none'
export const sayOf = (r: Rules, act: string): Say => r.acts[act] ?? 'no'
export const setArea = (r: Rules, area: string, l: Level): Rules => ({ ...r, areas: { ...r.areas, [area]: l } })
export const setAct = (r: Rules, act: string, s: Say): Rules => ({ ...r, acts: { ...r.acts, [act]: s } })

const list = (l: string[], most = 99) => (l.length > most ? `${l.slice(0, most).join(', ')} and ${l.length - most} more` : l.join(', '))
/** The four lines that say what somebody would be letting it do. Each area stands once, under the most it may do there. */
export function inWords(w: Words, most?: number): { key: 'delete' | 'change' | 'create' | 'view' | 'asks' | 'alone' | 'hidden'; label: string; text: string }[] {
  const del = w.delete, change = w.change.filter((a) => !del.includes(a)), create = w.create.filter((a) => !w.change.includes(a)), view = w.view.filter((a) => !w.create.includes(a))
  return ([['view', 'Only looks at', view], ['create', 'Adds to', create], ['change', 'Adds and changes', change], ['delete', 'Also deletes', del], ['asks', 'Asks first', w.asks], ['alone', 'Without asking', w.alone], ['hidden', "Can't see", w.hidden]] as const).filter(([, , l]) => l.length).map(([key, label, l]) => ({ key, label, text: list([...l], most) }))
}
export const STATUS_WORD: Record<Agent['status'], string> = { active: 'Active', paused: 'Paused', ended: 'Ended', expired: 'Ran out' }
export const OUTCOME: Record<Call['outcome'], string> = { ok: 'Done', failed: "Didn't work", refused: 'Not allowed', asked: 'Asked first' }
/** A day in the person's own time, ending when that day does. */
export const endOf = (day: string) => new Date(`${day}T23:59:59`).toISOString()
export const plain = (v: unknown): string => (v === null || v === undefined || v === '' ? 'nothing' : Array.isArray(v) ? v.map(plain).join(', ') : typeof v === 'object' ? Object.entries(v).map(([k, x]) => `${k}: ${plain(x)}`).join(', ') : String(v))
/** An agent is named with the person it worked for. */
export const byWhom = (agent: string | null | undefined, person: string | null | undefined, none = 'Keystead') => (agent ? `${agent}${person ? ` for ${person}` : ''}` : person ?? none)
