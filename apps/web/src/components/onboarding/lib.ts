import { useQuery } from '@tanstack/react-query'
import { BookOpen, CalendarPlus, CheckCheck, CircleHelp, FileSignature, ListTodo, PlaySquare, Upload, type LucideIcon } from 'lucide-react'
import { api, qs } from '@/lib/api'
import { useCan } from '@/lib/data'
import { shortDate } from '@/lib/format'

export type Face = { id: string; name: string; color?: string; avatar_url?: string | null; title?: string | null; active?: boolean; email?: string; phone?: string | null }
export type Kind = 'read' | 'watch' | 'do' | 'confirm' | 'questions' | 'upload' | 'meet' | 'sign'
export type WhoKind = 'newcomer' | 'buddy' | 'manager' | 'person' | 'role' | 'team'
export type Purpose = 'onboarding' | 'new_role' | 'project' | 'leaving'
export type Material = { id: string; kind: 'doc' | 'file' | 'folder' | 'board' | 'item' | 'agreement_template' | 'link' | 'video'; of?: string; url?: string; title: string; version?: number }
/** What the engine knows about a material right now. */
export type Shown = Material & { there: boolean; open: boolean; name?: string; mime?: string; size?: number; newer?: string | null; now?: number; updated_at?: string; path?: string }
export type Option = { id: string; text: string; right?: boolean }
export type Question = { id: string; text: string; kind: 'one' | 'many' | 'text' | 'scale'; options?: Option[]; optional?: boolean }
export type Due = { n: number; unit: 'workdays' | 'days' }
export type Step = { id: string; kind: Kind; title: string; text?: string; minutes?: number; required: boolean; who: { kind: WhoKind; id?: string }; due?: Due; yes?: 'buddy' | 'manager'; materials?: Material[]; questions?: Question[]; pass?: number; tries?: number; survey?: boolean; same_as?: string }
export type Phase = { id: string; name: string; day: number; until?: number; ordered?: boolean; intro?: string; steps: Step[] }
export type Content = { phases: Phase[] }
export type Problem = { stops: boolean; step?: string | null; phase?: string | null; text: string; what?: string; material?: string; of?: string; kind?: string; fix?: string | null }
export type Plan = { id: string; name: string; description: string | null; purpose: Purpose; icon: string | null; status: 'draft' | 'live' | 'archived'; everybody: boolean; job_role_ids: string[]; job_level_ids: string[]; freelancers: boolean; owner_id: string | null; version: number; changed: boolean; rev: number; published_at: string | null; steps_count: number; minutes: number; updated_at: string; under_way: number; finished: number }
export type FullPlan = Plan & { draft: Content; problems: Problem[]; materials: Shown[]; questions: Record<string, number>; owner: Face | null; can: { edit: boolean; delete: boolean } }
export type Gap = { kind: 'buddy' | 'manager' | 'steps'; what: 'nobody' | 'left' | 'away'; text: string; until?: string }
export type Journey = { id: string; user: Face | null; name: string; email: string | null; purpose: Purpose; status: 'waiting' | 'active' | 'paused' | 'done' | 'ended'; start_date: string; day: number; finished_on: string | null; ended_on: string | null; days: number | null; on_time: boolean | null; why: string | null; note: string | null; plans: { id: string; name: string; version: number; newer: boolean }[]; role: string | null; level: string | null; buddy: Face | null; manager: Face | null; steps_total: number; steps_done: number; late: number; stuck: boolean; last_step_on: string | null; gaps: Gap[]; next: { id: string; title: string; phase: string; waits_for_yes: boolean; due_on: string | null; late: boolean; people: Face[] } | null; can: { lead: boolean; answers: boolean } }
export type Result = { try: number; answers: Record<string, unknown>; points: number | null; out_of: number | null; passed: boolean; at: string }
export type View = Omit<Step, 'who' | 'materials' | 'due' | 'yes'> & { key: string | null; journey_id: string; plan_id: string | null; phase: string; phase_day: number; ordered: boolean; materials: Shown[]; who: WhoKind; people: Face[]; approver: 'buddy' | 'manager' | null; approver_user: Face | null; due_on: string | null; late: boolean; status: 'open' | 'check' | 'done' | 'skipped'; done_on: string | null; done_by: Face | null; why: string | null; note: string | null; tries_used: number; changed_since: boolean; asked_again: boolean; first: { id: string; title: string } | null; meeting: { id: string; starts_at: string; ends_at: string } | null; agreement: { id: string; status: string | null } | null; files: { id: string; name: string; mime: string; size: number }[]; comments: number; open_questions: number; asked_before: { id: string; question: string; answer: string; source: { title?: string; url?: string } | null; by: string | null }[]; results: Result[]; mine: boolean; can: Record<'done' | 'approve' | 'undo' | 'skip' | 'change' | 'meet' | 'prepare', boolean>; result?: Marks }
export type Marks = { passed: boolean; points: number | null; out_of: number | null; each: Record<string, boolean>; tries_left: number | null }
export type FullJourney = Journey & { phases: { name: string; day: number; ordered: boolean; total: number; done: number; minutes: number }[]; steps: View[]; me: Record<'newcomer' | 'buddy' | 'manager' | 'runs' | 'whole', boolean> }
export type MyStep = { id: string; journey_id: string; title: string; kind: Kind; phase: string; due_on: string | null; late: boolean; check: boolean; own: boolean; required: boolean; person: string; user: Face | null; minutes: number; purpose: Purpose }
export type Mine = { journeys: Journey[]; steps: MyStep[]; following: number }
export type Compare = { steps: { what: 'added' | 'changed' | 'dropped'; step: string; title: string; phase: string; changes?: { field: string; from?: unknown; to?: unknown }[] }[]; phases: { what: string; name: string; was?: string }[]; moved: boolean; added: number; changed: number; dropped: number; same: boolean }
export type Named = { id: string; name: string }
export type Choices = { roles: Named[]; levels: Named[]; teams: Named[]; agreement_templates: Named[] }

export const KINDS: { key: Kind; label: string; icon: LucideIcon; hint: string }[] = [
  { key: 'read', label: 'Read', icon: BookOpen, hint: 'A page, a file or a website' }, { key: 'watch', label: 'Watch', icon: PlaySquare, hint: 'A recording, from a link or a file' }, { key: 'do', label: 'Do', icon: ListTodo, hint: 'Something to get done' },
  { key: 'meet', label: 'Meet', icon: CalendarPlus, hint: 'A meeting, put into the calendar from here' }, { key: 'questions', label: 'Questions', icon: CircleHelp, hint: 'A quiz, or a survey' }, { key: 'confirm', label: 'Confirm', icon: CheckCheck, hint: 'Read and say so; kept with the version that was read' },
  { key: 'upload', label: 'Upload', icon: Upload, hint: 'Hand in a file' }, { key: 'sign', label: 'Sign', icon: FileSignature, hint: 'An agreement, made from a template' },
]
export const kindOf = (k: string) => KINDS.find((x) => x.key === k) ?? KINDS[2]!
export const PURPOSE: Record<Purpose, string> = { onboarding: 'New here', new_role: 'New role', project: 'Joining a project', leaving: 'Leaving' }
export const WHO: Record<WhoKind, string> = { newcomer: 'New person', buddy: 'Buddy', manager: 'Manager', person: 'One person', role: 'A job role', team: 'A team' }
export const STATE: Record<string, string> = { waiting: 'Waiting to join', active: 'Under way', paused: 'Paused', done: 'Finished', ended: 'Ended' }
export const TOUCHES = ['onboarding', 'notifications', 'my-work']
export const first = (n: string) => n.split(/[\s@]/)[0]!
export const share = (j: { steps_done: number; steps_total: number }) => (j.steps_total ? Math.round((j.steps_done / j.steps_total) * 100) : 0)
export const time = (m: number) => (m <= 0 ? '' : m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ''}`)
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`
/** Where in the plan somebody is, in words. The first day is day 1. */
export function dayWords(j: { day: number; purpose: Purpose; status: string; start_date: string }) {
  const last = j.purpose === 'leaving'; if (j.day < 0) return j.day === -1 ? (last ? 'Last day tomorrow' : 'Starts tomorrow') : `${last ? 'Last day in' : 'Starts in'} ${-j.day} days`
  if (j.day === 0) return last ? 'Last day today' : 'First day'; return last ? `Left ${shortDate(j.start_date)}` : `Day ${j.day + 1}`
}
/** The days of a phase in words, counted from the first day at work. */
export function phaseDays(p: { day: number; until?: number | null }) {
  const { day: a, until: z } = p; if (a < 0) return z != null && z < 0 ? `${-a} to ${-z} days before` : `From ${-a} days before`
  if (z == null) return `From day ${a + 1}`; return a === z ? `Day ${a + 1}` : `Days ${a + 1} to ${z + 1}`
}
export function dueWords(d?: Due) { if (!d) return 'By the end of the phase'; const u = d.unit === 'days' ? 'day' : 'working day'; return d.n === 0 ? 'On the first day' : `${plural(Math.abs(d.n), u)} ${d.n < 0 ? 'before' : 'after'} the first day` }

export const usePlans = (p: { status?: string; purpose?: string } = {}, on = true) => useQuery({ queryKey: ['onboarding', 'plans', p], queryFn: () => api.get<{ data: Plan[] }>(`/onboarding/plans${qs(p)}`).then((r) => r.data), enabled: on })
export const usePlan = (id: string) => useQuery({ queryKey: ['onboarding', 'plan', id], queryFn: () => api.get<FullPlan>(`/onboarding/plans/${id}`) })
export const useJourneys = (p: { status?: string; plan_id?: string } = {}) => useQuery({ queryKey: ['onboarding', 'journeys', p], queryFn: () => api.get<{ data: Journey[] }>(`/onboarding/journeys${qs(p)}`).then((r) => r.data) })
export const useJourney = (id: string) => useQuery({ queryKey: ['onboarding', 'journey', id], queryFn: () => api.get<FullJourney>(`/onboarding/journeys/${id}`) })
/** One's own way, and what one does for others. */
export const useMine = () => useQuery({ queryKey: ['onboarding', 'mine'], queryFn: () => api.get<Mine>('/onboarding/mine'), staleTime: 60_000, meta: { quiet: true } })
export const useChoices = (on = true) => useQuery({ queryKey: ['onboarding', 'choices'], queryFn: () => api.get<Choices>('/onboarding/choices'), enabled: on, staleTime: 300_000 })
export function useRights() { const can = useCan(); return { read: can('onboarding'), write: can('onboarding', true), reports: can('onboarding', 'analytics') } }
