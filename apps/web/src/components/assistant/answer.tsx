'use client'
/** The words of an answer, with its sources opened in place. Everything is drawn as text; nothing in an answer is loaded or run. */
import { useQuery } from '@tanstack/react-query'
import Link from 'next/link'
import { useState, type ReactNode } from 'react'
import { TriangleAlert, X } from 'lucide-react'
import { api } from '@/lib/api'
import { blocks, cell, inlines, marks, shown, type Turn } from '@/lib/assistant'
import { useMe, useSchema } from '@/lib/data'
import { said } from '@/lib/drill'
import { cn, human } from '@/lib/format'
import { recordUrl } from '@/lib/record-url'
import { show as written } from '@/components/reports/report-table'
import { Button, ErrorState, IconButton, Skeleton } from '@/components/ui'

const Marked = ({ s, bad }: { s: string; bad: string[] }) => <>{marks(s, bad).map((m, i) => (m.bad ? <mark key={i} title="This figure is in none of the sources" className="rounded-sm bg-warn-soft px-0.5 text-ink underline decoration-warn decoration-wavy underline-offset-2">{m.s}</mark> : m.s))}</>
function Line({ s, t, open, on }: { s: string; t: Turn; open: number | null; on: (n: number) => void }) {
  const res = useSchema().data?.resources, bad = t.checks.filter((c) => c.kind === 'figure').map((c) => c.text), lost = new Set(t.checks.filter((c) => c.kind === 'link').map((c) => c.text.toLowerCase()))
  return <>{inlines(s).map((x, i): ReactNode => {
    if (x.t === 'source') return <span key={i} className="whitespace-nowrap">{x.n.map((n) => t.sources.some((y) => y.n === n) || t.status === 'running' ? <button key={n} type="button" data-action="assistant.source" data-value={n} aria-expanded={open === n} aria-label={`Source ${n}: ${t.sources.find((y) => y.n === n)?.title ?? ''}`} title={t.sources.find((y) => y.n === n)?.title} onClick={() => on(n)} className={cn('ml-0.5 inline-grid h-4 min-w-4 place-items-center rounded-sm px-1 align-[2px] text-2xs font-medium', open === n ? 'bg-accent text-on-accent' : 'bg-sunken text-ink-2 hover:bg-hover hover:text-ink')}>{n}</button> : null)}</span>
    if (x.t === 'record') { const to = lost.has(`${x.type}:${x.id}`) ? null : recordUrl(x.type, x.id, res); return to ? <Link key={i} data-action="assistant.record" data-item={x.id} href={to} className="link">{x.s}</Link> : <span key={i}>{x.s}</span> }
    if (x.t === 'code') return <code key={i} className="rounded-sm bg-sunken px-1 font-mono text-[0.92em]">{x.s}</code>
    const inner = <Marked s={x.s} bad={bad} />; return x.t === 'bold' ? <strong key={i} className="font-semibold">{inner}</strong> : x.t === 'em' ? <em key={i}>{inner}</em> : <span key={i}>{inner}</span>
  })}</>
}
export function Answer({ t }: { t: Turn }) {
  const [open, setOpen] = useState<number | null>(null), on = (n: number) => t.status !== 'running' && setOpen(open === n ? null : n), L = (s: string) => <Line s={s} t={t} open={open} on={on} />, off = t.checks.filter((c) => c.kind === 'figure'), cited = t.sources.filter((s) => s.cited), other = t.sources.filter((s) => !s.cited)
  const chip = (s: Turn['sources'][number]) => <Button key={s.n} data-item={s.n} data-action="assistant.open-source" data-value={s.n} size="xs" variant="ghost" aria-expanded={open === s.n} className={cn(open === s.n && 'bg-hover text-ink')} onClick={() => on(s.n)}>{s.n} {s.title}</Button>
  return <div className="grid min-w-0 gap-2.5 text-sm leading-relaxed [overflow-wrap:anywhere]">
    {blocks(t.answer).map((b, i) => { switch (b.t) {
      case 'h': return <h3 key={i} className="mt-1 font-semibold">{L(b.s)}</h3>
      case 'code': return <pre key={i} className="overflow-x-auto rounded-md bg-sunken p-2.5 font-mono text-xs">{b.s}</pre>
      case 'ul': return <ul key={i} className="grid list-disc gap-1 pl-5">{b.items.map((x, k) => <li key={k}>{L(x)}</li>)}</ul>
      case 'ol': return <ol key={i} start={b.start} className="grid list-decimal gap-1 pl-5">{b.items.map((x, k) => <li key={k}>{L(x)}</li>)}</ol>
      case 'table': return <div key={i} className="overflow-x-auto rounded-md border border-line"><table className="w-full text-sm tabular-nums"><thead><tr className="border-b border-line text-left text-xs text-ink-3">{b.head.map((c, k) => <th key={k} className="px-2.5 py-1.5 font-medium">{L(c)}</th>)}</tr></thead><tbody>{b.rows.map((r, k) => <tr key={k} className="border-b border-line last:border-0">{b.head.map((_, j) => <td key={j} className="px-2.5 py-1.5 align-top">{L(r[j] ?? '')}</td>)}</tr>)}</tbody></table></div>
      default: return <p key={i} className="whitespace-pre-line">{L(b.s)}</p>
    } })}
    {off.length > 0 && <p role="note" data-item="checks" className="flex items-start gap-2 rounded-md bg-warn-soft px-3 py-2"><TriangleAlert className="mt-0.5 size-4 shrink-0 text-warn" /><span>{off.length === 1 ? 'One figure is' : `${off.length} figures are`} in none of the sources: {off.map((c) => c.text).join(', ')}. Look at the sources before you rely on {off.length === 1 ? 'it' : 'them'}.</span></p>}
    {t.status !== 'running' && t.sources.length > 0 && <div data-item="sources" className="-mx-1.5 flex flex-wrap items-center gap-x-1 gap-y-0.5 text-xs text-ink-3"><span className="px-1.5">{cited.length ? 'Sources' : 'Looked at'}</span>{(cited.length ? cited : other).map(chip)}{cited.length > 0 && other.length > 0 && <><span className="px-1.5">Also looked at</span>{other.map(chip)}</>}</div>}
    {t.status === 'done' && !t.sources.length && !t.cards.length && t.answer && <p className="text-xs text-ink-3">This answer rests on none of your data.</p>}
    {open !== null && <SourceView key={open} t={t} n={open} onClose={() => setOpen(null)} />}
  </div>
}
const plain = (v: unknown): string => (typeof v === 'boolean' ? (v ? 'Yes' : 'No') : Array.isArray(v) ? v.map(plain).join(', ') : v && typeof v === 'object' ? JSON.stringify(v) : String(v ?? ''))
const TYPE: Record<string, string> = { get_board: 'boards', get_item: 'items', query_items: 'items', my_work: 'items' }
/** What a source says now: the same question to the same tool, asked again with the rights of whoever looks. */
function SourceView({ t, n, onClose }: { t: Turn; n: number; onClose: () => void }) {
  const s = t.sources.find((x) => x.n === n), q = useQuery({ queryKey: ['assistant', 'source', t.id, n], queryFn: () => api.get<{ data: unknown }>(`/assistant/turns/${t.id}/sources/${n}`), staleTime: 30_000, retry: false }), res = useSchema().data?.resources, cur = useMe().data?.org.base_currency ?? 'USD', [all, setAll] = useState(false)
  if (!s) return null; const v = q.data ? shown(q.data.data) : null, kind = typeof s.args.resource === 'string' ? s.args.resource : TYPE[s.tool], most = all ? 200 : 8
  const asked = Object.entries(s.args).filter(([, x]) => x !== null && x !== '').map(([k, x]) => `${human(k)}: ${plain(x)}`)
  return <section aria-label={`Source ${n}`} data-item="source" data-value={n} className="grid gap-2 rounded-md border border-line bg-surface p-3"><header className="flex items-start gap-2"><div className="min-w-0 flex-1"><p className="font-medium">{n} {s.title}</p>{asked.length > 0 && <p className="line-clamp-3 text-xs text-ink-2">{asked.join(' · ')}</p>}</div><IconButton data-action="assistant.close-source" label="Close source" icon={X} onClick={onClose} /></header>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !v ? <Skeleton className="h-24" /> : <>
      {v.facts.length > 0 && <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-xs">{(v.rows.length ? v.facts.slice(0, 6) : v.facts).map(([k, x]) => <div key={k} className="contents"><dt className="text-ink-3">{human(k)}</dt><dd className="truncate">{typeof x === 'string' ? said(x) : plain(x)}</dd></div>)}</dl>}
      {v.rows.length > 0 && v.cols.length > 0 && <div className="overflow-x-auto"><table className="w-full text-xs tabular-nums"><thead><tr className="border-b border-line text-left text-ink-3">{v.cols.map((c) => <th key={c.key} className="px-1.5 py-1 font-medium whitespace-nowrap">{c.format ? c.label : human(c.label)}</th>)}</tr></thead><tbody>{v.rows.slice(0, most).map((r, i) => { const to = kind && typeof r.id === 'string' ? recordUrl(kind, r.id, res) : null; return <tr key={i} className="border-b border-line last:border-0">{v.cols.map((c, k) => { const x = cell(r, c.key), out = c.format ? written(x, c.format, cur) : typeof x === 'string' ? said(x) : plain(x); return <td key={c.key} data-item={c.key} className="max-w-56 truncate px-1.5 py-1">{k === 0 && to ? <Link data-action="assistant.source-record" data-item={String(r.id)} href={to} className="link">{out || 'Open'}</Link> : out || '–'}</td> })}</tr> })}</tbody></table></div>}
      {!v.rows.length && !v.facts.length && <p className="text-ink-2">It says nothing.</p>}
      <p className="flex flex-wrap items-center gap-2 text-xs text-ink-3"><span>As it is now, with your access{v.total !== undefined && v.total > v.rows.length ? `. ${v.rows.length} of ${v.total}` : ''}.</span>{v.rows.length > most && <Button data-action="assistant.source-all" size="xs" variant="ghost" onClick={() => setAll(true)}>Show all {v.rows.length}</Button>}</p></>}
  </section>
}
