'use client'
import { useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'
import { useSchema } from './data'
export type LiveEvent = { id: number; verb: string; object_type: string; object_id: string; board_id: string | null; actor_id: string | null }
/** Somebody has a doc open, and where in the text or on the canvas they are. */
export type Here = LiveEvent & { name: string; color: string | null; tab: string; version: number | null; anchor: number | null; head: number | null; x?: number | null; y?: number | null; hello: boolean; left: boolean }
const hearing = new Set<(h: Here) => void>(), opening = new Set<() => void>()
/** News arrives from now on, for the first time or again. */
export const onLive = (f: () => void) => { opening.add(f); return () => { opening.delete(f) } }
export const onHere = (f: (h: Here) => void) => { hearing.add(f); return () => { hearing.delete(f) } }
/** Pages that are worked out from other things: what changes on the left makes those on the right ask again. */
const FOLLOWS: Record<string, string[]> = {
  booking: ['planner', 'cover', 'calendar', 'booked'], time_off: ['planner', 'cover', 'calendar', 'leave', 'timesheets'], activity: ['calendar'], cover_plan: ['cover', 'planner', 'my-work', 'bookings'], item: ['cover'],
  time_entry: ['timesheets', 'calendar', 'planner'], timesheet: ['timesheets', 'time_entries'], project_member: ['prices', 'planner'], person_rate: ['prices'], people_profile: ['prices', 'planner'], job_level: ['prices'], job_role: ['prices'], rate: ['prices'], rate_card: ['prices'], rate_change: ['prices', 'time_entries'],
  approval: ['approvals', 'cover'], membership: ['members'], onboarding_plan: ['onboarding'], onboarding_journey: ['onboarding'], onboarding_step: ['onboarding'], onboarding_answer: ['onboarding'], update: ['onboarding'],
}
/** One SSE connection per tab. Events name what changed; matching queries refetch (coalesced to spare the server). */
export function useRealtime() {
  const qc = useQueryClient(); const { data } = useSchema()
  useEffect(() => {
    if (!data) return
    const table = new Map(data.resources.map((r) => [r.singular, r.key])); const dirty = new Set<string>(), worked = new Set<string>(); let timer: ReturnType<typeof setTimeout> | undefined, slow: ReturnType<typeof setTimeout> | undefined; let opened = false, es: EventSource, again: ReturnType<typeof setTimeout> | undefined
    const flush = () => { timer = undefined; for (const k of dirty) { const [head, id] = k.split(':'); void qc.invalidateQueries({ queryKey: id ? [head, id] : [head] }) } dirty.clear() }
    const recount = () => { slow = undefined; for (const k of worked) void qc.invalidateQueries({ queryKey: [k] }); worked.clear() }
    const connect = () => {
      es = new EventSource('/api/v1/events/stream')
      // Turned away rather than cut off: signed out, or closed for now. Ask which it is, and knock again; the browser doesn't by itself.
      es.onerror = () => { if (es.readyState !== EventSource.CLOSED) return; void qc.invalidateQueries({ queryKey: ['me'] }); clearTimeout(again); again = setTimeout(connect, 15_000) }
      es.onopen = () => { if (opened) void qc.invalidateQueries(); opened = true; for (const f of opening) f() } // catch up on anything missed while disconnected
      // A door was shut or opened, for everybody or for this person: ask for everything again.
      es.addEventListener('resync', () => void qc.invalidateQueries())
      es.onmessage = (m) => {
        const e = JSON.parse(m.data) as LiveEvent
        if (e.verb === 'here') { for (const f of hearing) f(e as Here); return }
        if (e.board_id) dirty.add(`board:${e.board_id}`)
        if (e.object_type === 'item') { dirty.add(`item:${e.object_id}`); dirty.add('my-work') } else dirty.add(table.get(e.object_type) ?? `${e.object_type}s`)
        const more = FOLLOWS[e.object_type]; if (more) { for (const k of more) worked.add(k); slow ??= setTimeout(recount, 1000) }
        dirty.add('notifications'); dirty.add('events')
        timer ??= setTimeout(flush, 250)
      }
    }
    connect()
    return () => { clearTimeout(timer); clearTimeout(slow); clearTimeout(again); es.close() }
  }, [data, qc])
}
