import { useQuery } from '@tanstack/react-query'
import { api, qs } from '@/lib/api'
import { shortDate } from '@/lib/format'

export type Face = { id: string; name: string; color?: string; avatar_url?: string | null; title?: string | null }
export type Piece = { key: string; kind: string; id: string; title: string; url: string | null; board: { id: string; name: string } | null; project: { id: string; name: string } | null; start_date: string | null; due_date: string | null; starts_at: string | null; hours: number | null; days: number; role_id: string | null; choices: string[]; why_not: string | null }
export type Summary = { tasks: number; hours: number; meetings: number; total: number; text: string }
export type Short = { id: string; user: Face; status: string; for_good: boolean; start_date: string; end_date: string | null; half_day: boolean; time_off_id: string | null; note: string | null; pieces_count: number; hours: number; people: Face[] }
export type Work = { user: Face; start_date: string; end_date: string | null; half_day: boolean; for_good: boolean; pieces: Piece[]; summary: Summary; hidden: number; covers: Short[]; needs_yes: boolean; all: boolean }
export type To = { user_id: string; hours?: number }
export type Choice = { key: string; choice: 'give' | 'later' | 'open'; to?: To[]; date?: string; role_id?: string }
export type Load = { user: Face; tasks: number; hours: number; free_before: number; free_after: number; too_full: string[]; note: string | null }
export type Preview = { ok: boolean; problems: { key: string; field: string; message: string }[]; needs_access: { user_id: string; name: string; object_type: string; title: string; why: string; may_add: boolean }[]; people: Load[]; uncovered: Summary; needs_yes: boolean; money?: { price_difference: number; cost_difference: number; currency: string } }
export type Candidate = { user: Face; role: { name: string } | null; can: boolean; why_not: string | null; may_add: boolean; reasons: string[]; free_before: number; free_after: number; fits: number; all_fits: boolean; note: string | null }
export type Suggestion = { pieces: (Choice & { title: string; reasons: string[] })[]; nobody: { key: string; title: string; why: string; hours: number | null }[]; people: Load[] }
export type Done = { id: string; kind: string; object_id: string; title: string | null; url: string | null; board: string | null; choice: string; state: string; why: string | null; hours: number | null; new_date: string | null; to: { user: Face; hours: number | null }[] }
export type Plan = Short & { pieces: Done[]; hidden: number; created_by: Face | null; said_yes: string[]; result: { text: string } | null; can: Record<'accept' | 'decline' | 'end' | 'extend' | 'undo', boolean>; too_full?: { name: string; days: string[] }[] }
export type Need = { time_off_id: string; user_id: string; user: Face; start_date: string; end_date: string; half_day: boolean; status: string; plan_id: string | null; summary: Summary; mine: boolean }
export type Covering = { plan_id: string; user: { id: string; name: string }; from: string; until: string; active: boolean }

/** Everything on screen that shows whose work something is. */
export const TOUCHES = ['cover', 'planner', 'bookings', 'boards', 'items', 'my-work', 'activities', 'calendar', 'recurring_rules', 'open-work', 'projects', 'approvals', 'notifications']
export const range = (a: string, z: string | null) => (!z ? `from ${shortDate(a)}` : a === z ? shortDate(a) : `${shortDate(a)} – ${shortDate(z)}`)
export const first = (n: string) => n.split(' ')[0]!
/** Where cover for somebody's absence is planned. */
export const coverUrl = (p: { user: string; from?: string; to?: string; time_off?: string; good?: boolean; back?: string }) => `/cover${qs({ user: p.user, from: p.time_off ? undefined : p.from, to: p.time_off ? undefined : p.to, time_off: p.time_off, for: p.good ? 'good' : undefined, back: p.back })}`
/** What the reader does for others, by task and booking. */
export const useCovering = () => useQuery({ queryKey: ['cover', 'mine'], queryFn: () => api.get<{ plans: Covering[]; tasks: Record<string, Covering>; bookings: Record<string, Covering> }>('/cover/mine'), staleTime: 60_000, meta: { quiet: true } })
export const useNeeds = (user?: string, days?: number, enabled = true) => useQuery({ queryKey: ['cover', 'needs', user, days], queryFn: () => api.get<{ data: Need[] }>(`/cover/needs${qs({ user_id: user, days })}`), enabled, staleTime: 60_000, meta: { quiet: true } })
/** The whole period in the terms of the engine. */
export type Period = { user_id: string; start_date?: string; end_date?: string; for_good?: boolean; half_day?: boolean; time_off_id?: string }
