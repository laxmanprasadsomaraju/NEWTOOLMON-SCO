'use client'
import { useQuery } from '@tanstack/react-query'
import { BookMarked, Download, History, Plus, Sparkles, Undo2, Upload } from 'lucide-react'
import Link from 'next/link'
import { useDeferredValue, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError, qs } from '@/lib/api'
import { search, undo, type Change, type CMetric, type CNote, type CTable, type Gap, type Whole } from '@/lib/context'
import { useAction } from '@/lib/data'
import { ago, human, num } from '@/lib/format'
import { Rows, useParam } from '@/components/business'
import { Button, Confirm, Dialog, Empty, ErrorState, PageFrame, Pill, SearchInput, TabPanel, Tabs } from '@/components/ui'
import { ExportDialog, ImportDialog } from './files'
import { NoteDialog } from './notes'
import { Describe, Trust } from './shared'
import { Systems } from './outside'
import { LineageView, Notes, TablePage } from './table'

/** `/context` lists what data there is; `?ref=deals` shows one table and `?tab=metrics&metric=won` one metric. */
export function ContextPage() {
  const [tab, setTab] = useParam('tab', 'tables'), [ref, setRef] = useParam('ref'), [q, setQ] = useState(''), words = useDeferredValue(q), [open, setOpen] = useState<'import' | 'export' | 'note' | null>(null), all = useQuery({ queryKey: ['context', 'all'], queryFn: () => api.get<Whole>('/context') }), d = all.data, at = ref.split('.')[0]!, t = d?.tables.find((x) => x.ref === at)
  if (ref) return <PageFrame title={t?.name ?? 'Table'} icon={BookMarked} crumbs={[{ label: 'Context', href: '/context' }]}><div className="@container max-w-5xl"><TablePage at={at} onOpen={setRef} /></div></PageFrame>
  return <PageFrame title="Context" icon={BookMarked} actions={<>{d?.can_edit && <Button data-action="context.import" icon={Upload} onClick={() => setOpen('import')}>Import</Button>}<Button data-action="context.export" icon={Download} onClick={() => setOpen('export')}>Export</Button></>}>
    <div className="@container grid max-w-5xl gap-4">
      <Ask onOpen={setRef} />
      {all.error ? <ErrorState error={all.error} retry={() => void all.refetch()} /> : <Tabs data-action="context.tab" value={tab} onChange={setTab} tabs={[{ value: 'tables', label: 'Tables', count: d?.tables.length }, { value: 'metrics', label: 'Metrics', count: d?.metrics.length }, { value: 'systems', label: 'Other systems', count: d?.systems.length }, { value: 'words', label: 'Words and rules' }, { value: 'gaps', label: 'What to add' }, { value: 'history', label: 'History' }]} end={tab === 'tables' ? <SearchInput data-action="context.find-table" value={q} onChange={setQ} placeholder="Find a table" /> : tab === 'words' && d?.can_edit ? <Button data-action="context.add-note" icon={Plus} onClick={() => setOpen('note')}>Add</Button> : undefined}>
        <TabPanel value="tables" className="pt-4">{d ? <TableList tables={search(d.tables, words)} onOpen={setRef} /> : <Rows n={8} />}</TabPanel><TabPanel value="metrics" className="pt-4">{d ? <Metrics list={d.metrics} can={d.can_edit} /> : <Rows n={8} />}</TabPanel>
        <TabPanel value="systems" className="pt-4">{d ? <Systems d={d} onOpen={setRef} /> : <Rows n={8} />}</TabPanel><TabPanel value="words" className="pt-4">{d ? <Words d={d} /> : <Rows n={8} />}</TabPanel><TabPanel value="gaps" className="pt-4"><Gaps onOpen={setRef} /></TabPanel><TabPanel value="history" className="pt-4"><Past /></TabPanel></Tabs>}
    </div>
    {open === 'import' && <ImportDialog onClose={() => setOpen(null)} />}{open === 'export' && <ExportDialog onClose={() => setOpen(null)} />}{open === 'note' && <NoteDialog kind="term" onClose={() => setOpen(null)} />}
  </PageFrame>
}

type Found = { tables: (CTable & { why: string[] })[]; metrics: (CMetric & { why: string[] })[]; rules: { id: string; text: string }[]; examples: { id: string; title?: string; text: string }[]; words: { id: string; title?: string; text: string }[]; not_understood: string[] }
/** The same answer an agent gets before it answers a question. */
function Ask({ onOpen }: { onOpen: (ref: string) => void }) {
  const [q, setQ] = useState(''), slow = useDeferredValue(q.trim()), r = useQuery({ queryKey: ['context', 'find', slow], enabled: slow.length > 2, placeholderData: (x) => x, queryFn: () => api.get<Found>(`/context/find${qs({ q: slow })}`) }), f = slow.length > 2 ? r.data : undefined, none = f && !f.tables.length && !f.metrics.length && !f.words.length
  return <div className="grid gap-3"><SearchInput data-action="context.ask" className="w-full max-w-xl" value={q} onChange={setQ} placeholder="Ask in your own words: how much did we invoice this year" />
    {f && <section aria-label="What fits" aria-live="polite" className="rounded-lg border border-line bg-surface p-4 text-sm">{none ? <p className="text-ink-2">Nothing here goes by these words. Add the word under Words and rules, so people and agents know what it means.</p> : <div className="grid gap-3">
      {f.metrics.length > 0 && <Group name="Metrics">{f.metrics.map((m) => <li key={m.ref} data-item={m.ref}><Link data-action="context.ask.metric" className="font-medium hover:underline" href={`/context?tab=metrics&metric=${m.key}`}>{m.name}</Link> <span className="text-ink-2">{m.definition}</span></li>)}</Group>}
      {f.tables.length > 0 && <Group name="Tables">{f.tables.map((t) => <li key={t.ref} data-item={t.ref}><button data-action="context.ask.table" className="font-medium hover:underline" onClick={() => onOpen(t.ref)}>{t.name}</button> <span className="text-ink-2">{t.why.join(', ')}</span></li>)}</Group>}
      {f.words.length > 0 && <Group name="Words">{f.words.map((w, i) => <li key={w.id ?? i}><span className="font-medium">{w.title}</span> <span className="text-ink-2">{w.text}</span></li>)}</Group>}{f.rules.length > 0 && <Group name="Rules">{f.rules.map((w, i) => <li key={w.id ?? i}>{w.text}</li>)}</Group>}{f.examples.length > 0 && <Group name="Answered before">{f.examples.map((w, i) => <li key={w.id ?? i}>{w.title}</li>)}</Group>}
      {f.not_understood?.length > 0 && <p className="text-ink-3">Not known here: {f.not_understood.join(', ')}</p>}</div>}</section>}</div>
}
const Group = ({ name, children }: { name: string; children: React.ReactNode }) => <div><h3 className="mb-1 text-xs text-ink-3">{name}</h3><ul className="grid gap-1">{children}</ul></div>

function TableList({ tables, onOpen }: { tables: CTable[]; onOpen: (ref: string) => void }) {
  if (!tables.length) return <Empty icon={BookMarked} title="No table goes by that name" body="Ask in your own words above, or search for part of the name." />
  return <ul className="divide-y divide-line rounded-lg border border-line bg-surface text-sm">{tables.map((t) => <li key={t.ref} data-item={t.ref}><button data-action="context.table" onClick={() => onOpen(t.ref)} className="grid w-full gap-x-4 px-3 py-2.5 text-left hover:bg-hover @2xl:grid-cols-[13rem_minmax(0,1fr)_9rem]">
    <span className="min-w-0"><span className="block truncate font-medium">{t.name}</span><span className="block truncate text-xs text-ink-3">{t.kind === 'type' ? 'Object type' : t.kind === 'outside' ? `In ${t.place}, described only` : t.place || 'Board'}</span></span><span className={t.about ? 'line-clamp-2 min-w-0 text-ink-2' : 'text-ink-3'}>{t.about ?? 'Not described yet'} <Trust certified={t.certified} /></span><span className="text-xs text-ink-3 @2xl:text-right">{t.kind === 'outside' ? `${num(t.field_count ?? 0)} ${t.field_count === 1 ? 'field' : 'fields'}` : <>{num(t.rows ?? 0)} {t.rows === 1 ? 'row' : 'rows'}{t.changed_at && <span className="@2xl:block"> {ago(t.changed_at)}</span>}</>}</span></button></li>)}</ul>
}
function Metrics({ list, can }: { list: CMetric[]; can: boolean }) {
  const [key] = useParam('metric'), [line, setLine] = useState<CMetric | null>(null), l = key ? [...list].sort((a, b) => Number(b.key === key) - Number(a.key === key)) : list
  if (!l.length) return <Empty icon={BookMarked} title="No metrics yet" body="A metric is a figure everyone works out the same way, such as revenue or open deals." />
  return <><ul className="divide-y divide-line rounded-lg border border-line bg-surface text-sm">{l.map((m) => <li key={m.ref} data-item={m.ref} aria-current={m.key === key || undefined} className="grid gap-1 px-3 py-3 aria-[current]:bg-active"><div className="flex flex-wrap items-center gap-2"><h3 className="text-sm">{m.name}</h3>{m.broken && <Pill>Doesn’t work: {m.broken}</Pill>}<Button data-action="context.metric.lineage" variant="ghost" size="xs" className="ml-auto" onClick={() => setLine(m)}>Where it comes from and goes</Button></div><Describe about={m.ref} text={m.about} can={can} certified={m.certified} from={m.about_from} /><p className="text-ink-2">{m.definition}</p>{m.used_by?.length ? <p className="text-xs text-ink-3">On {m.used_by.slice(0, 4).join(', ')}</p> : null}</li>)}</ul>
    <Dialog data-action="context.metric.lineage.view" size="xl" open={!!line} onOpenChange={(v) => !v && setLine(null)} title={line?.name ?? ''} description={line?.definition}>{line && <LineageView at={line.ref} />}</Dialog></>
}
function Words({ d }: { d: Whole }) {
  const terms: CNote[] = d.words.filter((w) => w.note_id).map((w) => ({ id: w.note_id!, about: w.about ?? 'org', about_name: w.about_name ?? undefined, kind: 'term', title: w.word, body: [w.means, w.also?.length ? `Also ${w.also.join(', ')}.` : ''].filter(Boolean).join(' '), synonyms: [], origin: w.from, updated_at: '', certified: w.certified, unconfirmed: w.from === 'import' || w.from === 'agent' ? !w.certified : false }))
  const by = new Map<string, string[]>(); for (const w of d.words) if (!w.note_id && w.about_name) by.set(w.about_name, [...(by.get(w.about_name) ?? []), w.word])
  return <div className="grid gap-6 text-sm">{!terms.length && !d.rules.length && !d.examples.length && <Empty icon={BookMarked} title="No words or rules of your own yet" body="Explain a word only your team uses, or write down how a figure has to be counted. Agents read this before they answer." />}
    {terms.length > 0 && <Notes title="Your words" notes={terms} can={d.can_edit} />}{d.rules.length > 0 && <Notes title="Rules" notes={d.rules} can={d.can_edit} />}{d.examples.length > 0 && <Notes title="Questions with their answer" notes={d.examples} can={d.can_edit} />}
    {by.size > 0 && <section aria-label="Other names"><h2 className="mb-2">Other names that are understood</h2><dl className="grid gap-x-4 gap-y-1.5 @2xl:grid-cols-[13rem_minmax(0,1fr)]">{[...by].map(([n, l]) => <div key={n} className="contents"><dt className="font-medium">{n}</dt><dd className="mb-1 text-ink-2">{l.join(', ')}</dd></div>)}</dl></section>}</div>
}
function Gaps({ onOpen }: { onOpen: (ref: string) => void }) {
  const q = useQuery({ queryKey: ['context', 'gaps'], queryFn: () => api.get<{ total: number; tables: number; tables_described: number; data: Gap[] }>('/context/gaps?limit=50') }), save = useAction((g: Gap) => api.post('/context-notes', { about: g.ref, kind: 'description', body: g.draft, origin: 'suggestion' }), ['context']), cert = useAction((g: Gap) => api.post('/context-notes/certify', g.note_id ? { id: g.note_id } : { about: g.ref }), ['context'])
  if (q.isPending) return <Rows n={6} />; if (q.error) return <ErrorState error={q.error} retry={() => void q.refetch()} />; if (!q.data.total) return <Empty icon={Sparkles} title="Nothing is missing" body="Everything that matters is described and agreed." />
  return <div className="grid gap-3 text-sm"><p className="text-ink-2">{num(q.data.tables_described)} of {num(q.data.tables)} tables are described. The most useful things to add come first.</p><ul className="divide-y divide-line rounded-lg border border-line bg-surface">{q.data.data.map((g, i) => <li key={`${g.kind}${g.ref}${i}`} data-item={g.ref} className="flex flex-wrap items-start gap-x-4 gap-y-2 px-3 py-3"><div className="min-w-0 flex-[1_1_20rem]"><p className="font-medium">{g.title}</p><p className="text-ink-2">{g.why}</p>{g.draft && <p className="mt-1 border-l-2 border-line-strong pl-2">{g.draft}</p>}</div>
    <div className="flex gap-2">{g.fix === 'describe' && g.draft && <Button data-action="context.gap.accept" loading={save.isPending && save.variables === g} onClick={() => save.mutate(g)}>Keep this text</Button>}{g.fix === 'certify' && <Button data-action="context.gap.certify" loading={cert.isPending && cert.variables === g} onClick={() => cert.mutate(g)}>This is right</Button>}{g.ref.startsWith('metric:') ? <Link data-action="context.gap.metric" href={`/context?tab=metrics&metric=${g.ref.slice(7)}`} className="inline-flex h-7.5 items-center px-2 text-sm hover:underline">Look</Link> : g.ref !== 'org' && <Button data-action="context.gap.open" variant="ghost" onClick={() => onOpen(g.ref)}>Look</Button>}</div></li>)}</ul></div>
}
function Past() {
  const [used, setUsed] = useState<{ h: Change; why: string } | null>(null)
  const go = (h: Change) => back.mutate(h, { onSuccess: () => setUsed(null), onError: (e) => (e instanceof ApiError && e.status === 409 && h.kind === 'formula' && !used ? setUsed({ h, why: e.message }) : toast.error(e.message)) })
  const q = useQuery({ queryKey: ['context', 'history'], queryFn: () => api.get<{ data: Change[] }>('/context/history?limit=100') }), back = useAction((h: Change) => (h.before ? api.post(`/context-history/${h.id}/restore${used?.h === h ? '?anyway=true' : ''}`, {}) : api.del(`/context-notes/${h.note_id}`)), ['context'], true)
  if (q.isPending) return <Rows n={6} />; if (q.error) return <ErrorState error={q.error} retry={() => void q.refetch()} />; if (!q.data.data.length) return <Empty icon={History} title="Nothing has been changed yet" body="Every description, rule and word you change is kept here, and can be brought back." />
  return <><Confirm data-action="context.history.anyway" open={!!used} onOpenChange={(v) => !v && setUsed(null)} title="Other figures depend on it" body={used?.why.split('. Send')[0] ?? ''} action="Bring it back" danger={false} loading={back.isPending} onConfirm={() => used && go(used.h)} /><ul className="divide-y divide-line rounded-lg border border-line bg-surface text-sm">{q.data.data.map((h) => <li key={h.id} data-item={h.id} className="flex items-start gap-3 px-3 py-2.5"><div className="min-w-0 flex-1 [overflow-wrap:anywhere]"><p><span className="font-medium">{h.about === 'org' ? h.after?.title ?? h.before?.title ?? 'Organisation' : h.about_name}</span> <span className="text-ink-3">{human(h.action)} by {h.by ?? 'the system'}{h.origin_name ? ` from ${h.origin_name}` : h.origin === 'agent' ? ' through an agent' : ''}, {ago(h.at)}</span></p>{h.before?.body && h.before.body !== h.after?.body && <p className="text-ink-3 line-through">{h.before.body}</p>}{h.after?.body && <p>{h.after.body}</p>}{h.before?.formula && h.before.formula !== h.after?.formula && <p className="font-mono text-xs text-ink-3 line-through">{h.before.formula}</p>}{h.after?.formula && h.before?.formula !== h.after.formula && <p className="font-mono text-xs text-ink-2">{h.after.formula}</p>}</div>{undo(q.data.data, h) && <Button data-action="context.history.restore" icon={Undo2} loading={back.isPending && back.variables === h} onClick={() => go(h)}>{h.before ? 'Bring back' : 'Take back'}</Button>}</li>)}</ul></>
}
