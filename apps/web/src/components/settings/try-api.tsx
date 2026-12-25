'use client'
import { useQuery } from '@tanstack/react-query'
import { Copy, Play } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useMemo, useState } from 'react'
import { api } from '@/lib/api'
import { useMe, useSchema } from '@/lib/data'
import { rowsOf } from '@/lib/rows'
import { address, LANGUAGES, listFor, operations, snippet, type Doc, type Language, type Operation } from '@/lib/snippets'
import { Button, Confirm, ErrorState, FormField, IconButton, Input, Pill, Select, Skeleton, Tabs, Textarea } from '@/components/ui'
import { copy } from './invite-dialog'
import { Panel } from './parts'
type Answer = { status: number; ms: number; size: number; body: string; headers: [string, string][] }
const SHOWN = ['content-type', 'etag', 'x-total-count', 'x-next-cursor', 'x-synced-until', 'idempotency-replayed', 'content-disposition']
export function TryApi() {
  const doc = useQuery({ queryKey: ['openapi'], queryFn: () => api.get<Doc>('/openapi.json'), staleTime: Infinity }), ops = useMemo(() => (doc.data ? operations(doc.data) : []), [doc.data]), [tag, setTag] = useState('Companies'), [id, setId] = useState('GET /r/companies')
  if (doc.error) return <ErrorState error={doc.error} retry={() => doc.refetch()} />; if (!doc.data) return <Skeleton className="h-80" />
  const here = ops.filter((o) => o.tag === tag), op = here.find((o) => o.id === id) ?? here[0]!
  return <><Panel title="Try the API" body={<>Pick a call to see it in your language, with your own records in it, and send it from here as yourself. For a script you need an <Link data-action="settings.try-api.access-token" className="link" href="/settings/api">access token</Link>.</>}>
    <div className="grid gap-3 sm:grid-cols-[minmax(0,14rem)_minmax(0,1fr)]"><FormField label="About">{(p) => <Select data-action="settings.try-api.about" {...p} value={tag} options={doc.data.tags.filter((t) => ops.some((o) => o.tag === t.name)).map((t) => ({ value: t.name, label: t.name }))} onChange={(v) => v && setTag(v)} />}</FormField>
      <FormField label="Call">{(p) => <Select data-action="settings.try-api.call" {...p} value={op.id} options={here.map((o) => ({ value: o.id, label: `${o.summary} · ${o.id}` }))} onChange={(v) => v && setId(v)} />}</FormField></div></Panel>
    <Try key={op.id} op={op} /></>
}
/** The record a call is tried with: the first one the caller can see. */
function useOwn(op: Operation) {
  const resources = useSchema().data?.resources, me = useMe().data, list = resources ? listFor(op, resources.map((r) => r.key)) : null, refs = resources && op.path.match(/^\/r\/(\w+)/) ? (resources.find((r) => r.key === op.path.split('/')[2])?.fields ?? []).filter((f) => f.type === 'ref' && typeof f.of === 'string' && f.of !== 'users' && op.example && f.name in (op.example as object)) : []
  return useQuery({
    queryKey: ['try-api', op.id, list, refs.length], enabled: !!resources && !!me, staleTime: 60_000, retry: false,
    queryFn: async () => {
      const first = async (path: string): Promise<string> => { const r = rowsOf(await api.get<{ id: string }[]>(path).catch(() => [] as { id: string }[])); return r[0]?.id ?? '' }
      const id = !list ? '' : list === 'items' ? await first('/boards').then((b) => (b ? first(`/boards/${b}/items?limit=1`) : '')) : await first(list), body = op.example && typeof op.example === 'object' && !Array.isArray(op.example) ? { ...(op.example as Record<string, unknown>) } : op.example
      if (body && !Array.isArray(body) && typeof body === 'object') { const b = body as Record<string, unknown>; for (const f of refs) b[f.name] = (await first(`/r/${f.of as string}?limit=1`)) || b[f.name]; for (const k of ['user_id', 'owner_id', 'manager_id']) if (k in b) b[k] = me!.user.id; if ('board_id' in b) b.board_id = (await first('/boards')) || b.board_id }
      return { id, body }
    },
  })
}
function Try({ op }: { op: Operation }) {
  const own = useOwn(op), [v, set] = useState<Record<string, string>>({}), [body, setBody] = useState<string | null>(null), [lang, setLang] = useState<Language>('curl'), [origin, setOrigin] = useState(''), [ask, setAsk] = useState(false), [busy, setBusy] = useState(false), [res, setRes] = useState<Answer | null>(null), [err, setErr] = useState<string | null>(null)
  useEffect(() => { setOrigin(location.origin); setLang((l) => (LANGUAGES.find((x) => x === localStorage.getItem('ks:api-language')) ?? l)) }, [])
  const blanks = op.params.filter((p) => p.in === 'path'), query = op.params.filter((p) => p.in === 'query'), first = blanks[0]?.name, vals = { ...(first && own.data?.id ? { [first]: own.data.id } : {}), ...v }, text = op.hasBody ? body ?? JSON.stringify(own.data?.body ?? op.example ?? {}, null, 2) : undefined
  const path = address(op, vals), open = blanks.filter((p) => !vals[p.name]?.trim()), wrong = text === undefined || !text.trim() ? null : (() => { try { JSON.parse(text); return null } catch (e) { return `This isn't JSON yet: ${(e as Error).message}` } })(), code = snippet(lang, { method: op.method, url: `${origin}/api/v1${path}`, path, body: text?.trim() || undefined })
  const send = async () => {
    setBusy(true); setErr(null); const at = performance.now()
    try {
      const r = await fetch(`/api/v1${path}`, { method: op.method, credentials: 'same-origin', headers: { 'x-keystead': '1', ...(text?.trim() ? { 'content-type': 'application/json' } : {}) }, body: text?.trim() || undefined }), type = r.headers.get('content-type') ?? '', blob = await r.blob(), ms = performance.now() - at
      let s = /json|text|xml|calendar/.test(type) ? await blob.slice(0, 200_000).text() : blob.size ? `A file of ${blob.size.toLocaleString()} bytes` : ''
      if (type.startsWith('application/json') && blob.size <= 200_000) try { s = JSON.stringify(JSON.parse(s), null, 2) } catch { /* shown as it came */ }
      setRes({ status: r.status, ms, size: blob.size, body: blob.size > 200_000 ? `${s}\n…` : s, headers: SHOWN.flatMap((h) => (r.headers.get(h) ? [[h, r.headers.get(h)!] as [string, string]] : [])) })
    } catch { setErr("Can't reach the server. Check your connection and try again.") }
    setBusy(false); setAsk(false)
  }
  return <><section className="grid grid-cols-[minmax(0,1fr)] gap-4 border-b border-line py-6"><div><h2 className="flex flex-wrap items-center gap-2 text-base"><Pill>{op.method}</Pill><code className="font-mono text-sm break-all">{op.path}</code></h2>{op.description && <p className="mt-1 max-w-prose text-sm text-ink-2">{op.description}</p>}</div>
    {(blanks.length > 0 || query.length > 0) && <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">{[...blanks, ...query].map((p) => <FormField key={p.name} data-item={p.name} label={p.name} required={p.in === 'path'} hint={p.description}>{(f) => p.schema?.enum ? <Select data-action="settings.try-api.choice" {...f} clearable value={vals[p.name] ?? null} options={p.schema.enum.map((x) => ({ value: x, label: x }))} onChange={(x) => set({ ...v, [p.name]: x ?? '' })} /> : <Input data-action="settings.try-api.value" data-value={p.name} {...f} className="font-mono text-xs" value={vals[p.name] ?? ''} onChange={(e) => set({ ...v, [p.name]: e.target.value })} />}</FormField>)}</div>}
    {text !== undefined && <FormField label="Body" error={wrong ?? undefined} hint="JSON. Names and emails work wherever an id does.">{(p) => <Textarea data-action="settings.try-api.body" {...p} spellCheck={false} rows={Math.min(16, Math.max(4, text.split('\n').length + 1))} className="font-mono text-xs" value={text} onChange={(e) => setBody(e.target.value)} />}</FormField>}
    <div><Tabs data-action="settings.try-api.language" value={lang} onChange={(l) => { setLang(l as Language); try { localStorage.setItem('ks:api-language', l) } catch { /* storage blocked */ } }} tabs={LANGUAGES.map((l) => ({ value: l, label: l }))} /><div className="relative mt-3"><pre tabIndex={0} aria-label={`The call in ${lang}`} className="max-h-96 overflow-auto rounded-md bg-sunken p-3 pr-11 font-mono text-xs leading-relaxed">{code}</pre><IconButton data-action="settings.try-api.copy" label="Copy the code" icon={Copy} className="absolute top-1.5 right-1.5" onClick={() => copy(code)} /></div></div>
    <div className="flex flex-wrap items-center gap-3"><Button data-action="settings.try-api.send" variant="primary" loading={busy} disabled={!!wrong || open.length > 0 || op.file || own.isLoading} onClick={() => (op.method === 'GET' ? void send() : setAsk(true))}><Play />Send it</Button><p className="text-sm text-ink-2">{op.file ? 'This call takes a file. Use the code above or the command line.' : open.length ? `Fill in ${open.map((p) => p.name).join(' and ')} first.` : op.method === 'GET' ? 'Reads only. Nothing changes.' : 'Works on your real data, as you.'}</p></div>{err && <p role="alert" className="text-sm text-danger">{err}</p>}</section>
    <section className="py-6" aria-live="polite">{res ? <><h2 className="mb-2 flex flex-wrap items-center gap-2 text-base">Answer <Pill color={res.status < 300 ? 'var(--ok)' : 'var(--danger)'}>{res.status}</Pill><span className="text-sm font-normal text-ink-2 tabular-nums">{Math.round(res.ms)} ms, {res.size < 1000 ? `${res.size} bytes` : `${(res.size / 1000).toFixed(1)} KB`}</span></h2>{res.headers.length > 0 && <dl className="mb-3 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-0.5 font-mono text-xs">{res.headers.map(([k, x]) => <div key={k} className="contents"><dt className="text-ink-2">{k}</dt><dd className="truncate" title={x}>{x}</dd></div>)}</dl>}<pre tabIndex={0} aria-label="Answer" className="max-h-[32rem] overflow-auto rounded-md bg-sunken p-3 font-mono text-xs leading-relaxed">{res.body || 'Done. There is nothing to show.'}</pre></> : op.answer !== undefined ? <><h2 className="mb-2 text-base">What comes back</h2><pre tabIndex={0} aria-label="Example answer" className="max-h-96 overflow-auto rounded-md bg-sunken p-3 font-mono text-xs leading-relaxed">{JSON.stringify(op.answer, null, 2)}</pre></> : <p className="text-sm text-ink-2">The answer appears here.</p>}</section>
    <Confirm data-action="settings.try-api.send-for-real" open={ask} onOpenChange={setAsk} title="Send this for real?" body={`${op.method} ${path} works on your real data, as if you had done it in the app.`} action="Send it" loading={busy} onConfirm={() => void send()} /></>
}
