'use client'
import { Upload } from 'lucide-react'
import { useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, qs } from '@/lib/api'
import type { ImportRow, Preview } from '@/lib/context'
import { useAction } from '@/lib/data'
import { cn, num } from '@/lib/format'
import { Button, Checkbox, Dialog, FormField, Select } from '@/components/ui'

const FORMATS: [string, string, string][] = [['markdown', 'Text to read (Markdown)', 'For people, and for any assistant you paste it into'], ['json', 'Everything (JSON)', 'To bring into another Keystead'], ['csv', 'Glossary (CSV)', 'Words, tables and fields for a spreadsheet'], ['osi', 'Semantic model (OSI)', 'The open exchange format for semantic layers'], ['dbt', 'Models and metrics (dbt)', 'A YAML file with models, metrics and synonyms'], ['openmetadata', 'Catalogue (OpenMetadata)', 'Tables, glossary and metrics'], ['atlas', 'Catalogue (Apache Atlas)', 'Entities and glossary terms'], ['unity', 'Catalogue (Unity Catalog)', 'Tables with comments, and metric views']]
export function ExportDialog({ onClose }: { onClose: () => void }) {
  const [format, setFormat] = useState('markdown'), [all, setAll] = useState(false), q = (download: boolean) => `/context/export${qs({ format, tables: all ? 'all' : 'used', ...(download ? { download: true } : {}) })}`
  const copy = useAction(async () => { const r = await api.get<{ content: string }>(q(false)); await navigator.clipboard.writeText(r.content); toast.success('Copied') })
  return <Dialog data-action="context.export.dialog" open onOpenChange={(v) => !v && onClose()} title="Export the context" description="What you may see: tables, meanings, metrics, words and rules. No records are included." footer={<><Button data-action="context.export.copy" loading={copy.isPending} onClick={() => copy.mutate(undefined)}>Copy</Button><a data-action="context.export.download" href={`/api/v1${q(true)}`} download className="inline-flex h-7.5 items-center rounded-md bg-accent px-2.5 text-sm font-medium text-on-accent hover:bg-accent-hover" onClick={() => setTimeout(onClose, 100)}>Download</a></>}>
    <div className="grid gap-4"><FormField label="As" hint={FORMATS.find((f) => f[0] === format)![2]}>{(p) => <Select {...p} data-action="context.export.format" value={format} options={FORMATS.map(([value, label]) => ({ value, label }))} onChange={(v) => v && setFormat(v)} />}</FormField>
      <label className="flex items-center gap-2 text-sm"><Checkbox data-action="context.export.all" checked={all} onChange={setAll} label="Also tables that are empty and unused" />Also tables that are empty and unused</label></div></Dialog>
}

const NAME: Record<ImportRow['action'], string> = { add: 'New', change: 'Different here', unclear: 'Which one?', skip: "Doesn't fit", same: 'Already here' }
/** A file is first shown against what is here. Only what the reader leaves ticked is written. */
export function ImportDialog({ onClose }: { onClose: () => void }) {
  const input = useRef<HTMLInputElement>(null), [file, setFile] = useState<{ name: string; content: string } | null>(null), [seen, setSeen] = useState<Preview | null>(null), [choices, setChoices] = useState<Record<string, string>>({}), [no, setNo] = useState<Set<number>>(new Set()), [yes, setYes] = useState<Set<number>>(new Set())
  const send = useAction((b: object) => api.post<Preview>('/context/import', b), ['context']), look = (f: { name: string; content: string }, c: Record<string, string>) => send.mutate({ ...f, choices: c }, { onSuccess: (r) => { setSeen(r); setNo(new Set()); setYes(new Set()) } })
  const read = async (f?: File) => { if (!f) return; if (f.size > 5 << 20) { toast.error('Keep the file under 5 MB'); return } const x = { name: f.name, content: await f.text() }; setFile(x); setChoices({}); look(x, {}) }
  const pick = (n: number, ref: string | null) => { if (!file || !ref) return; const c = { ...choices, [n]: ref }; setChoices(c); look(file, c) }
  const count = seen ? seen.rows.filter((r) => (r.action === 'add' && !no.has(r.n)) || (r.action === 'change' && yes.has(r.n))).length : 0
  const go = () => send.mutate({ ...file, choices, dry_run: false, stamp: seen!.stamp, skip: [...no], replace: [...yes] }, { onSuccess: (r) => { toast.success(`${num(r.done!.added)} added, ${num(r.done!.changed)} changed`); onClose() } })
  return <Dialog data-action="context.import.dialog" size="lg" open onOpenChange={(v) => !v && onClose()} title="Bring in context" description="A glossary, a context file, or an export from a data catalogue or semantic layer. You see what would change before anything does." footer={seen && <><Button data-action="context.import.other" onClick={() => input.current?.click()}>Another file</Button><Button data-action="context.import.do" variant="primary" disabled={!count} loading={send.isPending} onClick={go}>{count ? `Bring in ${num(count)}` : 'Nothing to bring in'}</Button></>}>
    <input ref={input} data-action="context.import.file" type="file" aria-label="File" accept=".md,.markdown,.json,.yaml,.yml,.csv,.txt" className="hidden" onChange={(e) => { void read(e.target.files?.[0]); e.target.value = '' }} />
    {!seen ? <button data-action="context.import.choose" onClick={() => input.current?.click()} onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); void read(e.dataTransfer.files[0]) }} className="grid w-full justify-items-center gap-1 rounded-lg border border-dashed border-line-strong px-4 py-10 text-sm hover:bg-hover"><Upload className="size-6 text-ink-3" /><span className="font-medium">{send.isPending ? 'Reading' : 'Choose a file, or drop it here'}</span><span className="text-ink-3">Markdown, JSON, YAML or CSV</span></button>
      : <div className="grid gap-4 text-sm"><p className="text-ink-2">What comes in is marked with {file?.name} as its origin until someone here certifies it.{seen.shortened && ` ${seen.shortened}.`}</p>
        {(['unclear', 'change', 'add', 'skip'] as const).map((a) => { const l = seen.rows.filter((r) => r.action === a); return l.length > 0 && <section key={a} aria-label={NAME[a]}><h3 className="mb-1.5">{NAME[a]} <span className="font-normal text-ink-3">{num(l.length)}</span></h3><ul className="divide-y divide-line rounded-lg border border-line">{l.slice(0, 200).map((r) => <li key={r.n} data-item={String(r.n)} className="flex items-start gap-2.5 px-3 py-2">
          {(a === 'add' || a === 'change') && <Checkbox data-action="context.import.take" className="mt-0.5" checked={a === 'add' ? !no.has(r.n) : yes.has(r.n)} label={`Take ${r.here ?? r.name}`} onChange={(v) => { const [s, set] = a === 'add' ? [no, setNo] as const : [yes, setYes] as const, x = new Set(s); if (v === (a === 'change')) x.add(r.n); else x.delete(r.n); set(x) }} />}
          <div className="min-w-0 flex-1 [overflow-wrap:anywhere]"><p className="font-medium">{r.here ?? r.name}</p>{r.now && <p className="text-ink-3 line-through">{r.now}</p>}{r.then && a !== 'skip' && <p>{r.then}</p>}<p className={cn('text-xs text-ink-3')}>{r.why}</p></div>
          {a === 'unclear' && <Select data-action="context.import.which" aria-label={`What ${r.name} is here`} className="w-48" value={null} options={[...(r.candidates ?? []).map((c) => ({ value: c.ref, label: c.name })), { value: 'skip', label: 'Leave it out' }]} onChange={(v) => pick(r.n, v)} />}</li>)}</ul>{l.length > 200 && <p className="mt-1 text-xs text-ink-3">and {num(l.length - 200)} more</p>}</section> })}
        {seen.counts.same > 0 && <p className="text-ink-3">{num(seen.counts.same)} say what is already here.</p>}</div>}
  </Dialog>
}
