'use client'
import { Check, ChevronRight, Clock, SkipForward, X } from 'lucide-react'
import { date } from '@/lib/format'
import { cn } from '@/lib/format'
import { all, find, round, unmetText, waysOf, type Flow, type FlowCatalog, type RunStep } from '@/lib/workflow'
import { human } from '@/lib/format'
const ICON = { ok: [Check, 'text-ok'], failed: [X, 'text-danger'], waiting: [Clock, 'text-warn'], skipped: [SkipForward, 'text-ink-3'] } as const
/** What a run did, step by step, with what each step was given and why paths weren't taken. */
export function Timeline({ steps, flow, catalog, rest }: { steps: RunStep[]; flow?: Flow; catalog: FlowCatalog; /** Lists what is still to come. */ rest?: boolean }) {
  const label = (t: string) => [...catalog.flow, ...catalog.actions].find((x) => x.type === t)?.label ?? human(t), seen = new Set(steps.map((s) => s.step_id)), next = rest && flow ? all(flow.flow).filter((s) => !seen.has(s.id) && find(flow.flow, s.id)?.at.in === null) : []
  if (!steps.length && !next.length) return <p className="text-sm text-ink-2">No steps ran.</p>
  return <ol className="relative grid gap-3 before:absolute before:inset-y-2 before:left-[9px] before:w-px before:bg-line">{steps.map((s) => { const [I, tone] = ICON[s.status], d = s.detail ?? {}, step = flow && find(flow.flow, s.step_id)?.step, way = step && d.decision ? waysOf(step).find((w) => w.slot === d.decision)?.label : null, r = round(s.path)
    return <li key={s.path} data-item={s.path} className="relative pl-7"><span className="absolute top-0.5 left-0 grid size-5 place-items-center rounded-full bg-raised"><I className={cn('size-4', tone)} /></span><p className="text-sm"><span className="font-medium">{label(s.type)}</span>{r && <span className="text-ink-3"> (round {r})</span>}{s.finished_at && <time className="float-right text-xs text-ink-3" dateTime={s.finished_at}>{date(s.finished_at, 'd MMM HH:mm:ss')}</time>}</p>{s.summary && <p className={cn('text-sm break-words', s.status === 'failed' ? 'text-danger' : 'text-ink-2')}>{s.summary}{way && !s.summary.includes(way) ? `. ${way}` : ''}</p>}
      {s.status === 'waiting' && (d.until || d.deadline || d.due_at) && <p className="text-xs text-ink-3">{d.until ? `Until ${date(d.until, 'EEE d MMM yyyy, HH:mm')}` : `At the latest ${date(d.deadline ?? d.due_at, 'EEE d MMM yyyy, HH:mm')}`}</p>}
      {Array.isArray(d.unmet) && <p className="text-xs text-ink-3">{d.unmet.map(unmetText).join('; ')}</p>}
      {Array.isArray(d.why) && d.why.length > 0 && <ul className="text-xs text-ink-3">{d.why.map((w: { branch: number; unmet: Parameters<typeof unmetText>[0][] }) => <li key={w.branch}>Not “{(step?.branches?.[w.branch]?.name) || `path ${w.branch + 1}`}”: {w.unmet.map(unmetText).join('; ')}</li>)}</ul>}
      {(d.input || d.tries) && <details className="group mt-0.5 text-xs"><summary data-action="flow.timeline.details" className="flex w-fit cursor-pointer list-none items-center gap-1 text-ink-3 hover:text-ink"><ChevronRight className="size-3 transition-transform group-open:rotate-90" />Details</summary>{d.tries && <ul className="mt-1 pl-4 text-danger">{d.tries.map((t: { at: string; error: string }, i: number) => <li key={i}>{date(t.at, 'd MMM HH:mm')}: {t.error}</li>)}</ul>}{d.input && <pre className="mt-1 max-h-48 overflow-auto rounded-md bg-sunken p-2 whitespace-pre-wrap">{JSON.stringify(d.input, null, 2)}</pre>}</details>}</li> })}
    {next.map((s) => <li key={`next-${s.id}`} className="relative pl-7 opacity-60"><span aria-hidden className="absolute top-1.5 left-1.5 size-2 rounded-full border border-line-strong bg-raised" /><span className="text-sm">{label(s.type)}</span></li>)}</ol>
}
