'use client'
/** Answering a quiz or a survey, and reading what was answered. */
import { Check, X } from 'lucide-react'
import { cn } from '@/lib/format'
import { Textarea } from '@/components/ui'
import type { Marks, Question, Result } from './lib'

export type Answers = Record<string, unknown>
export const missing = (qs: Question[], a: Answers) => qs.filter((q) => !q.optional && (a[q.id] == null || a[q.id] === '' || (Array.isArray(a[q.id]) && !(a[q.id] as unknown[]).length))).length
export function Asked({ qs, value, onChange, marks, survey }: { qs: Question[]; value: Answers; onChange: (a: Answers) => void; marks?: Marks | null; survey?: boolean }) {
  const set = (id: string, v: unknown) => onChange({ ...value, [id]: v })
  return <ol className="grid grid-cols-1 gap-5">{qs.map((q, i) => { const v = value[q.id], ok = marks?.each[q.id]
    return <li key={q.id} data-item={q.id}><fieldset className="min-w-0"><legend className="mb-2 flex w-full items-start gap-2 text-sm font-medium"><span className="text-ink-3 tabular-nums">{i + 1}.</span><span className="flex-1">{q.text}{q.optional && <span className="font-normal text-ink-2"> (optional)</span>}</span>{ok !== undefined && <span className={cn('flex shrink-0 items-center gap-1 text-xs', ok ? 'text-ok' : 'text-danger')}>{ok ? <Check className="size-3.5" /> : <X className="size-3.5" />}{ok ? 'Right' : 'Not right yet'}</span>}</legend>
      <div className="pl-5">{q.kind === 'text' ? <Textarea data-action="onboarding.answer.text" aria-label={q.text} value={String(v ?? '')} onChange={(e) => set(q.id, e.target.value)} rows={3} />
        : q.kind === 'scale' ? <div className="grid max-w-md gap-1"><div role="radiogroup" aria-label={q.text} className="grid grid-cols-5 gap-1.5">{[1, 2, 3, 4, 5].map((n) => <label key={n} className={cn('grid h-9 cursor-pointer place-items-center rounded-md border text-sm tabular-nums has-focus-visible:ring-2 has-focus-visible:ring-accent', v === n ? 'border-accent bg-accent text-on-accent' : 'border-line-strong hover:bg-hover')}><input type="radio" className="sr-only" data-action="onboarding.answer.scale" data-value={n} name={q.id} checked={v === n} onChange={() => set(q.id, n)} />{n}</label>)}</div><p className="flex justify-between text-xs text-ink-2"><span>Not at all</span><span>Completely</span></p></div>
        : <div className="grid grid-cols-1 gap-1.5">{(q.options ?? []).map((o) => { const on = q.kind === 'many' ? Array.isArray(v) && v.includes(o.id) : v === o.id; return <label key={o.id} data-item={o.id} className={cn('flex min-h-9 cursor-pointer items-center gap-2.5 rounded-md border px-3 py-1.5 text-sm has-focus-visible:ring-2 has-focus-visible:ring-accent', on ? 'border-ink bg-hover' : 'border-line hover:bg-hover')}><input type={q.kind === 'many' ? 'checkbox' : 'radio'} name={q.id} data-action="onboarding.answer.choose" data-value={o.id} checked={on} onChange={() => set(q.id, q.kind === 'many' ? (on ? (v as string[]).filter((x) => x !== o.id) : [...((v as string[]) ?? []), o.id]) : o.id)} className="size-4 accent-[var(--accent)]" />{o.text}</label> })}{q.kind === 'many' && !survey && <p className="text-xs text-ink-2">More than one can be right.</p>}</div>}</div></fieldset></li> })}</ol>
}
/** What somebody answered, for them and their manager. */
export function Given({ qs, r }: { qs: Question[]; r: Result }) {
  const word = (q: Question, v: unknown) => q.kind === 'scale' ? `${v} of 5` : q.kind === 'text' ? String(v ?? '') : (Array.isArray(v) ? v : [v]).map((x) => q.options?.find((o) => o.id === x)?.text ?? '').join(', ')
  return <dl className="grid grid-cols-1 gap-2 text-sm">{qs.filter((q) => r.answers[q.id] != null).map((q) => <div key={q.id}><dt className="text-ink-2">{q.text}</dt><dd className="font-medium whitespace-pre-wrap">{word(q, r.answers[q.id])}</dd></div>)}</dl>
}
