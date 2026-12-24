'use client'
import { useQuery } from '@tanstack/react-query'
import Link from 'next/link'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useSchema } from '@/lib/data'
import { why } from '@/lib/duplicates'
import { num } from '@/lib/format'
import { decision, tally, toMapping, type Job, type Plan, type PreviewRow, type TableMap, type TablePreview } from '@/lib/import-map'
import { Stats } from '@/components/business'
import { LevelPill } from '@/components/duplicates/similar'
import { Button, ErrorState, Select, Spinner } from '@/components/ui'
/** What the import would do, table by table, with the rows a person has to settle. Nothing has been written yet. */
export function Check({ job, plan, put }: { job: Job; plan: Plan; put: (name: string, m: TableMap) => void }) {
  // Decisions are added up here, so only a different mapping asks the engine again.
  const bare = toMapping({ ...plan, tables: Object.fromEntries(Object.entries(plan.tables).map(([n, t]) => [n, { ...t, decisions: undefined, unsure: undefined }])) })
  const q = useQuery({ queryKey: ['import', 'preview', job.id, bare], retry: false, staleTime: 0, gcTime: 60_000, refetchOnWindowFocus: false, queryFn: () => api.post<{ tables: TablePreview[] }>(`/import/${job.id}/preview`, { mapping: bare }) })
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  if (!q.data) return <div role="status" className="grid justify-items-center gap-3 py-20 text-center"><Spinner className="size-7" /><h2 className="text-lg">Comparing with what you have</h2><p className="max-w-sm text-sm text-ink-2">Nothing is written yet. A large file takes a minute.</p></div>
  return <><p className="text-ink-2">Nothing is written yet. This is what the import will do.</p>{q.data.tables.map((t) => <One key={t.name} t={t} map={plan.tables[t.name]!} set={(m) => put(t.name, m)} />)}</>
}
const PAGE = 25
function One({ t, map, set }: { t: TablePreview; map: TableMap; set: (m: TableMap) => void }) {
  const [shown, setShown] = useState(PAGE), done = map.decisions ?? {}, unsure = map.unsure ?? 'create', n = tally(t, done, unsure), label = useSchema().data?.resources.find((r) => r.key === t.target)?.label.toLowerCase() ?? 'items', ask = t.existing === 'ask', left = t.unsure - Object.keys(done).length
  const decide = (row: number, v: string | null) => { const d = { ...done }; if (v) d[row] = v; else delete d[row]; set({ ...map, decisions: d }) }
  const all = (f: (r: PreviewRow) => string) => set({ ...map, decisions: Object.fromEntries(t.unsure_rows.map((r) => [r.row, f(r)])) })
  return <section aria-label={t.name} data-item={t.name} className="grid gap-3"><h2 className="text-base">{t.name} <span className="font-normal text-ink-2">{num(t.rows)} rows as {label}</span></h2>
    <Stats items={[{ label: 'New', value: num(n.new) }, { label: 'Already here', value: num(n.matched), note: n.matched ? { update: 'Updated', skip: 'Left as they are', ask: 'Updated', create: 'Same id as before' }[t.existing] : undefined }, { label: 'Unsure', value: num(n.unsure), tone: n.unsure ? 'warn' : undefined, note: n.unsure ? (ask || unsure === 'skip' ? 'Left out unless you decide' : 'Added as new unless you decide') : undefined }, { label: 'Twice in the file', value: num(n.in_file), note: n.in_file ? 'Joined into one' : undefined }, n.skipped > 0 && { label: 'Left out', value: num(n.skipped) }]} />
    {t.unsure_rows.length > 0 && <div><div className="mb-2 flex flex-wrap items-center gap-2"><h3 className="min-w-52 flex-1 text-sm font-medium">{ask ? 'Rows that look like something you have' : 'Rows we aren’t sure about'}</h3><Button data-action="import.check.all-closest" size="xs" onClick={() => all((r) => decision(r.candidates[0]!))}>All are the closest match</Button><Button data-action="import.check.all-new" size="xs" onClick={() => all(() => 'create')}>All are new</Button>{!ask && <Select data-action="import.check.undecided" aria-label="Rows without a decision" className="h-7 w-52" value={unsure} options={[{ value: 'create', label: 'Undecided: add as new' }, { value: 'skip', label: 'Undecided: leave out' }]} onChange={(v) => v && set({ ...map, unsure: v as 'create' | 'skip' })} />}</div>
      <ul className="divide-y divide-line border-y border-line">{t.unsure_rows.slice(0, shown).map((r) => { const c = r.candidates[0]!; return <li key={r.row} data-item={r.row} className="grid gap-2 py-2.5 text-sm md:grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)_15rem] md:items-center"><span className="min-w-0"><span className="text-xs text-ink-3">Row {num(r.row)}</span><span className="block font-medium break-words">{r.title || 'Untitled'}</span></span><span className="min-w-0"><span className="flex flex-wrap items-center gap-1.5"><LevelPill level={c.level} />{c.url ? <Link data-action="import.check.open" href={c.url} target="_blank" className="break-words underline underline-offset-2">{c.title}</Link> : <span className="break-words">{c.title}, row {c.row}</span>}</span><span className="text-xs text-ink-2">{why(c.reasons)}{r.candidates.length > 1 ? `, and ${r.candidates.length - 1} more` : ''}</span></span><Select data-action="import.check.decide" aria-label={`Row ${r.row}, ${r.title}`} clearable placeholder={ask || unsure === 'skip' ? 'Left out' : 'Added as new'} value={done[r.row] ?? null} options={[...r.candidates.map((x) => ({ value: decision(x), label: `It is ${x.title}${x.row ? `, row ${x.row}` : ''}`, hint: why(x.reasons) })), { value: 'create', label: 'It is new' }, { value: 'skip', label: 'Leave it out' }]} onChange={(v) => decide(r.row, v)} /></li> })}</ul>
      {t.unsure_rows.length > shown && <Button data-action="import.check.more" className="mt-2" onClick={() => setShown(shown + 100)}>Show more ({num(t.unsure_rows.length - shown)})</Button>}{t.unsure > t.unsure_rows.length && <p className="mt-2 text-sm text-ink-2">{num(t.unsure - t.unsure_rows.length)} more unsure rows aren’t listed. They are {ask || unsure === 'skip' ? 'left out' : 'added as new'}; you can sort them out under Duplicates or in a second run.</p>}
      <p role="status" className="mt-2 text-sm text-ink-2">{left ? `${num(left)} without a decision` : 'All decided'}</p></div>}
    {t.matched_rows.length > 0 && <details className="text-sm"><summary data-action="import.check.matched" className="cursor-pointer font-medium">Matched for you</summary><ul className="mt-2 grid gap-1 text-ink-2">{t.matched_rows.map((r) => { const c = r.candidates[0]!; return <li key={r.row}>Row {r.row}, <span className="text-ink">{r.title}</span> is <span className="text-ink">{c.title}</span>{c.row ? `, row ${c.row}` : ''} ({why(c.reasons).toLowerCase()})</li> })}</ul></details>}</section>
}
