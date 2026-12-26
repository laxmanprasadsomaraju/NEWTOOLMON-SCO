'use client'
/** Widgets that show a saved report. They follow it, so what they show is looked up here, with the reader's own rights. */
import { Link2Off } from 'lucide-react'
import { ApiError } from '@/lib/api'
import { useRow } from '@/lib/data'
import type { Settings, Widget, WidgetType } from '@/lib/widgets'

export type Linked = { id: string; name: string }
export function useLinked(w: Widget): { widget: Widget; linked?: Linked; state: 'ready' | 'wait' | 'gone' | 'error'; error?: Error; retry: () => void } {
  const id = w.settings.report_id, q = useRow('saved_reports', id), r = q.data, retry = () => void q.refetch()
  if (!id) return { widget: w, state: 'ready', retry }
  if (q.error && !r) return { widget: w, retry, error: q.error, state: q.error instanceof ApiError && [403, 404, 410].includes(q.error.status) ? 'gone' : 'error' }
  if (!r) return { widget: w, state: 'wait', retry }
  // The period and people the report starts with stay behind: here the dashboard's filters decide.
  const { filters: _f, reach: _r, ...own } = (r.settings ?? {}) as Settings & { filters?: unknown }
  return { widget: { ...w, type: r.type as WidgetType, title: w.title || String(r.name), settings: { ...own, ...(w.settings.reach && { reach: w.settings.reach }) } }, linked: { id, name: String(r.name) }, state: 'ready', retry }
}
/** The same words whether it is gone or closed: its name is not for those who may not open it. */
export const GoneBody = () => <div className="grid h-full place-content-center justify-items-center gap-1.5 px-3 text-center text-sm text-ink-3"><Link2Off aria-hidden className="size-5" /><p>This report was deleted or isn’t open to you.</p></div>
