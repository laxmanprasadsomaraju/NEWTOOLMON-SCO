'use client'
/** Values changed right in the lines of a report: the pencil, the keyboard, many lines at once, paste, fill down, and taking it back. */
import dynamic from 'next/dynamic'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, ListChecks, Loader2, Pencil, Redo2, TriangleAlert, Undo2 } from 'lucide-react'
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ComponentProps, type MouseEvent, type ReactNode, type RefObject } from 'react'
import { toast } from 'sonner'
import { api, ApiError } from '@/lib/api'
import { parseTsv, pasteTargets, toTsv } from '@/lib/boards/clipboard'
import { calls, linesOf, loadSpec, MOST, readText, same, send, stay, type Changeable, type Held, type Outcome, type Rule, type Said, type Spec, type Undo, type Want, type Within } from '@/lib/change'
import { useSchema } from '@/lib/data'
import { cn } from '@/lib/format'
import type { Look } from '@/lib/look'
import { useNames } from '@/components/boards/context'
import type { Datum } from '@/components/charts'
import type { Col, DataTable } from '@/components/data-table'
import { Button, Checkbox, Dialog, Popover, Select, Skeleton } from '@/components/ui'
import { Typed, TYPED, type Move } from './change-typed'

/** The pickers come once somebody opens one, so pages that only show figures stay light. */
const Picked = dynamic(() => import('./change-editor').then((m) => m.Picked), { ssr: false, loading: () => <Skeleton className="h-8" /> })

/** Where a table of records stands. Without it, as on a public page, nothing can be changed. */
export const Changing = createContext<{ source: string; within?: Within; rule?: Rule | null; /** Set while a report is being made: what may be changed is chosen in the columns too. */ setRule?: (r: Rule | undefined) => void; /** What is asked for. Another question starts afresh. */ sign?: string } | null>(null)
type State = { s: 'saving' | 'saved' } | { s: 'no'; why: string } | { s: 'other'; now: unknown; want: Want }
type Open = { row: string; key: string; initial?: string }
type Left = { name: string; key: string; reason: string }
const at = (row: string, key: string) => `${row}|${key}`, held = (h: Held | undefined, f: Said | undefined) => (h && (h.table ?? f?.table) && (h.field ?? f?.field) ? { id: h.id, table: (h.table ?? f!.table)!, field: (h.field ?? f!.field)! } : null)
const specKey = (table: string, field: string) => ['changeable', 'spec', table, field]
export type Change = ReturnType<typeof useChange>

/** What a table of records needs so its values can be changed. `rows` are the ids of the lines, in order. */
export function useChange({ keys, rows, name, text, label }: { keys: string[]; rows: string[]; /** What a line is called. */ name: (row: string) => string; /** A cell as it reads. */ text: (row: string, key: string) => string; label: (key: string) => string }) {
  const on = useContext(Changing), qc = useQueryClient(), resources = useSchema().data?.resources, { names } = useNames(), [live, setLive] = useState(false), [states, setStates] = useState<Record<string, State>>({}), [open, setOpen] = useState<Open | null>(null), [cur, setCur] = useState<{ row: string; key: string } | null>(null), [to, setTo] = useState<{ row: string; key: string } | null>(null), [ticked, setTicked] = useState<Set<string>>(new Set()), [past, setPast] = useState<{ table: string; undo: Undo }[][]>([]), [next, setNext] = useState<{ table: string; undo: Undo }[][]>([]), [touched, setTouched] = useState<Set<string>>(new Set()), [said, setSaid] = useState<Record<string, string>>({}), [many, setMany] = useState(false), [left, setLeft] = useState<Left[] | null>(null), box = useRef<HTMLDivElement>(null)
  const may = !!on && on.rule?.on !== false && rows.length > 0, ask = { source: on?.source ?? '', fields: keys, in: on?.within }
  const head = useQuery({ queryKey: ['changeable', 'fields', ask], enabled: may || (!!on?.setRule && !!on.source), staleTime: 60_000, retry: false, queryFn: () => api.post<Changeable>('/query/changeable', ask) })
  const ids = useMemo(() => rows.slice(0, MOST), [rows]), fields = head.data?.fields ?? {}, can = useCallback((k: string) => !!head.data?.on && !!head.data.fields[k]?.can && (!on?.rule?.fields?.length || on.rule.fields.includes(k)), [head.data, on?.rule]), any = may && keys.some(can)
  // Which record holds each value is asked for once somebody comes near the table.
  const body = useQuery({ queryKey: ['changeable', 'rows', ask, ids], enabled: any && live, staleTime: 15_000, placeholderData: (o: Changeable | undefined) => o, queryFn: () => api.post<Changeable>('/query/changeable', { ...ask, ids }) }), look = body.data?.rows
  const [sign, setSign] = useState(on?.sign); if (sign !== on?.sign) { setSign(on?.sign); setTouched(new Set()); setTicked(new Set()); setSaid({}); setStates({}); setCur(null); setTo(null); setOpen(null) }
  // A cell asks under the same key, so it reads with `load`: with `spec` it would wait for itself.
  const load = (h: { table: string; field: string }) => loadSpec(h.table, h.field, resources ?? []), spec = (h: { table: string; field: string }) => qc.fetchQuery({ queryKey: specKey(h.table, h.field), staleTime: 60_000, queryFn: () => load(h) })
  /** The values of the lines, asked for right away when nobody came near before. */
  const seen = async () => look && ids.every((i) => look[i]) ? look : (await qc.fetchQuery({ queryKey: ['changeable', 'rows', ask, ids], staleTime: 15_000, queryFn: () => api.post<Changeable>('/query/changeable', { ...ask, ids }) })).rows
  const place = (row: string, key: string, l = look) => held(l?.[row]?.[key], fields[key]), refresh = () => qc.invalidateQueries({ predicate: (q) => q.queryKey.some((k) => k === 'widget' || k === 'drill' || k === 'findings') || q.queryKey[0] !== 'changeable' && !!on && [on.source, 'board', 'item', ...Object.values(fields).flatMap((f) => f.table ?? [])].includes(String(q.queryKey[0])) || (q.queryKey[0] === 'changeable' && q.queryKey[1] === 'rows') })
  const paint = (l: Want[], s: State | null) => setStates((o) => { const n = { ...o }; for (const w of l) for (const r of rows) if (r === w.row) { if (s) n[at(w.row, w.key)] = s; else delete n[at(w.row, w.key)] } return n })
  const keep = (table: string, o: Outcome) => { const now = new Map(o.changed.map((c) => [c.id, c.now])); qc.setQueriesData<Changeable>({ queryKey: ['changeable', 'rows'] }, (a) => a && { ...a, rows: Object.fromEntries(Object.entries(a.rows).map(([r, m]) => [r, Object.fromEntries(Object.entries(m).map(([k, h]) => { const p = held(h, a.fields[k]), n = p && p.table === table ? now.get(p.id) : undefined; return [k, n && p!.field in n ? { ...h, value: n[p!.field], label: undefined } : h] }))])) }) }
  /** Saves at once and says in each cell how it went. */
  async function save(wants: Want[], quiet = false): Promise<Outcome[]> {
    const list = wants.filter((w) => !same(w.value, w.was)); if (!list.length) return []
    // Every line that shows the same record shows it being changed.
    const shown = list.flatMap((w) => rows.filter((r) => { const p = place(r, w.key); return r === w.row || (p && p.id === w.at.id && p.table === w.at.table && p.field === w.at.field) }).map((row) => ({ ...w, row })))
    paint(shown, { s: 'saving' }); setSaid((o) => ({ ...o, ...Object.fromEntries(shown.filter((w) => w.text !== undefined).map((w) => [at(w.row, w.key), w.text!])) }))
    const out: Outcome[] = [], undo: { table: string; undo: Undo }[] = [], bad: Left[] = [], drop = (l: Want[]) => setSaid((o) => { const n = { ...o }; for (const w of l) delete n[at(w.row, w.key)]; return n })
    for (const c of calls(list)) {
      const mine = shown.filter((w) => w.at.table === c.table && c.update.some((u) => u.id === w.at.id))
      try {
        const o = await send(c, on?.within); out.push(o); if (o.undo) undo.push({ table: c.table, undo: o.undo }); keep(c.table, o)
        const no = new Map(o.left.map((l) => [l.id, l])); paint(mine.filter((w) => !no.has(w.at.id)), { s: 'saved' }); setTouched((t) => new Set([...t, ...mine.filter((w) => !no.has(w.at.id)).map((w) => w.row)]))
        for (const l of o.left) { const w = linesOf(shown, c.table, l.id); drop(w); if (l.code === 'changed' && l.now) for (const x of w) paint([x], { s: 'other', now: l.now[x.at.field], want: x }); else paint(w, { s: 'no', why: l.reason }); bad.push({ name: name(w[0]?.row ?? ''), key: w[0]?.key ?? '', reason: l.reason }) }
      } catch (e) { const why = e instanceof ApiError ? e.message : 'It wasn’t saved. Try again.'; drop(mine); paint(mine, { s: 'no', why }); bad.push(...mine.map((w) => ({ name: name(w.row), key: w.key, reason: why }))) }
    }
    if (undo.length) { setPast((p) => [...p.slice(-49), undo]); setNext([]) } const n = undo.reduce((a, u) => a + u.undo.update.length, 0)
    if (list.length > 1 && n && !quiet) toast(`${n} ${n === 1 ? 'record' : 'records'} changed`, { action: { label: 'Undo', onClick: () => void turn(undo, 'back') } })
    if (bad.length === 1) toast.error(bad[0]!.reason); else if (bad.length) toast.error(`${bad.length} weren’t changed`, { action: { label: 'See which', onClick: () => setLeft(bad) } })
    await refresh(); setTimeout(() => setStates((o) => Object.fromEntries(Object.entries(o).filter(([, s]) => s.s !== 'saved'))), 1600); return out
  }
  /** Undo and redo are changes like any other: what somebody else changed after stays. */
  async function turn(l: { table: string; undo: Undo }[], way: 'back' | 'forth') {
    const back: { table: string; undo: Undo }[] = []; let no = 0; for (const u of l) { try { const o = await send({ table: u.table, ...u.undo }, on?.within); keep(u.table, o); if (o.undo) back.push({ table: u.table, undo: o.undo }); no += o.left.length } catch (e) { toast.error((e as Error).message); no++ } }
    if (way === 'back') { setPast((p) => p.filter((x) => x !== l)); if (back.length) setNext((n) => [...n, back]) } else { setNext((n) => n.filter((x) => x !== l)); if (back.length) setPast((p) => [...p, back]) }
    setSaid({}); setStates({}); if (no) toast.error(`${no} stayed as ${no === 1 ? 'it is' : 'they are'}: somebody changed ${no === 1 ? 'it' : 'them'} after you`); else toast(way === 'back' ? 'Taken back' : 'Done again'); await refresh()
  }
  const undo = past.length ? () => void turn(past[past.length - 1]!, 'back') : undefined, redo = next.length ? () => void turn(next[next.length - 1]!, 'forth') : undefined
  const change = { on: any, live: () => setLive(true), can, fields, why: (k: string) => (may && head.data && !can(k) ? fields[k]?.why ?? null : null), rows, keys, names, look, place, seen, spec, load, states, open, setOpen, cur, setCur, to, setTo, ticked, setTicked, said, save, undo, redo, touched, setTouched, many, setMany, left, setLeft, box, name, text, label, within: on?.within, rule: on?.rule, setRule: on?.setRule, paint, setSaid }
  return change
}

/** One value. It looks as it always does until somebody comes near its line. */
export function ChangeCell({ ch, row, k, num, link, children }: { ch: Change; row?: string; k: string; num?: boolean; /** What is shown opens the record, so only the pencil changes it. */ link?: boolean; children: ReactNode }) {
  const it = row ?? '', st = ch.states[at(it, k)], open = ch.open?.row === it && ch.open.key === k, p = ch.place(it, k), spec = useQuery({ queryKey: p ? specKey(p.table, p.field) : ['changeable', 'spec', 'none'], enabled: open && !!p, staleTime: 60_000, queryFn: () => ch.load(p!) }).data
  if (!row || !ch.on || !ch.can(k)) return <>{children}</>
  const text = ch.said[at(it, k)], shown = text !== undefined ? <span className={cn(!text && 'text-ink-3')}>{text || '–'}</span> : children, h = ch.look?.[it]?.[k], far = !!ch.fields[k]?.through, n = far && h ? ch.rows.filter((r) => ch.look?.[r]?.[k]?.id === h.id).length : 0, name = `${ch.label(k)} of ${ch.name(it)}`
  const done = (v: unknown, t?: string, move?: Move) => { ch.setOpen(null); if (v !== undefined && p && h) void ch.save([{ row: it, key: k, at: p, value: v, was: h.value, text: spec && ['minutes', 'number', 'date', 'datetime'].includes(spec.kind) ? undefined : t }]); requestAnimationFrame(() => step(ch, it, k, move)) }, cancel = () => { ch.setOpen(null); requestAnimationFrame(() => step(ch, it, k)) }
  const first = !ch.cur || !ch.rows.includes(ch.cur.row) ? it === ch.rows[0] && k === ch.keys.find(ch.can) : ch.cur.row === it && ch.cur.key === k, inside = within(ch, it, k), busy = st?.s === 'saving', mark = st?.s === 'saving' ? <Loader2 aria-label="Saving" className="size-3 shrink-0 animate-spin text-ink-3" /> : st?.s === 'saved' ? <Check aria-label="Saved" className="size-3 shrink-0 text-ok" /> : st ? <TriangleAlert aria-label={st.s === 'no' ? st.why : 'Changed by somebody else'} className="size-3 shrink-0 text-danger" /> : null
  if (open && spec && TYPED.includes(spec.kind) && !far) return <Typed spec={spec} value={h?.value} initial={ch.open!.initial} name={name} onDone={done} onCancel={cancel} className={cn('-mx-1 h-6.5 w-[calc(100%+0.5rem)] min-w-24 px-1', num && 'text-right')} />
  const box = cn('group/cell -mx-1 inline-flex min-h-6 w-[calc(100%+0.5rem)] min-w-6 items-center gap-1 rounded px-1 text-left align-middle outline-none group-hover/line:ring-1 group-hover/line:ring-line hover:bg-sunken hover:ring-line-strong focus-visible:ring-2 focus-visible:ring-accent', num && 'justify-end', inside && 'bg-accent-soft ring-1 ring-accent', open && 'bg-sunken ring-1 ring-ink', st && st.s !== 'saving' && st.s !== 'saved' && 'ring-1 ring-danger', busy && 'text-ink-2'), pen = <Pencil aria-hidden className="size-3 shrink-0 text-ink-3 opacity-0 group-hover/cell:opacity-100 group-focus-visible/cell:opacity-100 pointer-coarse:opacity-60" />
  const press = <button type="button" data-action="reports.change.edit" data-cell={k} data-item={k} tabIndex={first ? 0 : -1} aria-label={`Change ${name}: ${text ?? ch.text(it, k)}`} title={st?.s === 'no' ? st.why : undefined} className={link ? cn('group/cell grid size-6 shrink-0 place-items-center rounded outline-none hover:bg-sunken focus-visible:ring-2 focus-visible:ring-accent', inside && 'bg-accent-soft') : box}>{link ? pen : <>{num && pen}<span className={cn('min-w-0 flex-1 truncate', num && 'text-right')}>{shown}</span>{mark}{!num && pen}</>}</button>
  const face = link ? <span className="inline-flex max-w-full items-center gap-1"><span className="min-w-0 truncate">{shown}</span>{mark}{!open && !st ? press : null}</span> : press
  if (st?.s === 'other' && !open) return <Popover open className="w-72 p-3" trigger={face}><Clash ch={ch} st={st} row={it} k={k} /></Popover>
  if (!open) return face
  return <Popover open onOpenChange={(v) => { if (!v) ch.setOpen(null) }} className="w-72 p-2" trigger={link ? <span className="inline-flex max-w-full items-center">{shown}</span> : press}><div data-region="reports.change" onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); cancel() } }}>
    {far && h && <p className="mb-2 px-1 text-xs text-ink-2">This changes <span className="font-medium text-ink">{h.of ?? 'the linked record'}</span>{n > 1 ? `, shown in ${n} lines` : ''}</p>}
    {!ch.look ? <Skeleton className="h-8" /> : !h ? <p className="p-1 text-sm text-ink-2">{far ? 'Nothing is linked here, or you can’t open it.' : 'You can’t change this one.'}</p> : spec ? <Picked spec={spec} value={h.value} label={h.label ?? ch.text(it, k)} initial={ch.open!.initial} name={name} onDone={done} onCancel={cancel} /> : <Skeleton className="h-8" />}</div></Popover>
}
/** Two people at once: both values, and a choice. */
function Clash({ ch, st, row, k }: { ch: Change; st: Extract<State, { s: 'other' }>; row: string; k: string }) {
  const say = (v: unknown) => (v === null || v === undefined || v === '' ? 'empty' : typeof v === 'object' ? 'another value' : names(ch, String(v)))
  return <div data-region="reports.change.clash" className="grid gap-2 text-sm"><p className="font-medium">Somebody changed this in the meantime</p><p className="text-ink-2">It is now <span className="text-ink">{say(st.now)}</span>. You chose <span className="text-ink">{st.want.text ?? say(st.want.value)}</span>.</p><div className="flex gap-2"><Button data-action="reports.change.keep-theirs" onClick={() => { ch.paint([st.want], null); step(ch, row, k) }}>Keep theirs</Button><Button data-action="reports.change.use-mine" variant="primary" onClick={() => void ch.save([{ ...st.want, was: st.now }])}>Use mine</Button></div></div>
}
const names = (ch: Change, v: string) => ch.names.users.get(v) ?? (/^[0-9a-f-]{36}$/.test(v) ? 'another record' : v)

const cells = (box: HTMLElement | null) => [...(box?.querySelectorAll<HTMLElement>('tr[data-line]') ?? [])].map((r) => ({ row: r.dataset.line!, cells: [...r.querySelectorAll<HTMLElement>('[data-cell]')] }))
const spot = (g: ReturnType<typeof cells>, x: { row: string; key: string } | null) => { const r = g.findIndex((l) => l.row === x?.row), c = r < 0 ? -1 : g[r]!.cells.findIndex((e) => e.dataset.cell === x!.key); return r < 0 || c < 0 ? null : { r, c } }
/** The lines and columns that are picked out, as they stand on the page. */
function range(ch: Pick<Change, 'box' | 'cur' | 'to'>) { const g = cells(ch.box.current), a = spot(g, ch.cur), z = spot(g, ch.to) ?? a; if (!a || !z) return null; const r = [Math.min(a.r, z.r), Math.max(a.r, z.r)] as const, c = [Math.min(a.c, z.c), Math.max(a.c, z.c)] as const; return { g, r, c, keys: g[r[0]]!.cells.slice(c[0], c[1] + 1).map((e) => e.dataset.cell!), lines: g.slice(r[0], r[1] + 1).map((l) => l.row) } }
function within(ch: Change, row: string, k: string) { if (!ch.cur || !ch.to) return false; const a = ch.rows.indexOf(ch.cur.row), z = ch.rows.indexOf(ch.to.row), i = ch.rows.indexOf(row), c = ch.keys.filter(ch.can), x = c.indexOf(ch.cur.key), y = c.indexOf(ch.to.key), j = c.indexOf(k); return i >= Math.min(a, z) && i <= Math.max(a, z) && j >= Math.min(x, y) && j <= Math.max(x, y) }
function step(ch: Change, row: string, key: string, move?: Move | 'up') {
  const g = cells(ch.box.current), p = spot(g, { row, key }); if (!p) return; const r = p.r + (move === 'down' ? 1 : move === 'up' ? -1 : 0), line = g[Math.max(0, Math.min(g.length - 1, r))]!, e = line.cells[Math.max(0, Math.min(line.cells.length - 1, p.c + (move === 'right' ? 1 : move === 'left' ? -1 : 0)))]; if (e) { e.focus(); e.scrollIntoView({ block: 'nearest', inline: 'nearest' }) }
}
/** Around the table: keys, copying, pasting, and what can be done with several values. */
export function ChangeBox({ ch, children, className }: { ch: Change; children: ReactNode; className?: string }) {
  const now = useRef(ch); useEffect(() => { now.current = ch })
  const write = async (list: { row: string; key: string; text?: string; from?: Held }[]) => {
    const c = now.current, l = await c.seen(), wants: Want[] = []; let skip = 0
    for (const x of list) { const p = c.place(x.row, x.key, l), h = l?.[x.row]?.[x.key]; if (!p || !h) { skip++; continue } if (x.from) { wants.push({ row: x.row, key: x.key, at: p, value: x.from.value, was: h.value, text: x.text }); continue } try { const s = await c.spec(p), v = await readText(s, x.text ?? '', c.names); if (v.ok) wants.push({ row: x.row, key: x.key, at: p, value: v.value, was: h.value, text: v.text }); else skip++ } catch { skip++ } }
    if (skip) toast(`${skip} ${skip === 1 ? 'value was' : 'values were'} left as is`, { description: 'What was pasted doesn’t fit there.' }); await c.save(wants)
  }
  const down = () => { const c = now.current, s = range(c); if (!s) return; const top = s.r[0] === s.r[1] ? s.g[s.r[0] - 1]?.row : s.lines[0], to = s.r[0] === s.r[1] ? s.lines : s.lines.slice(1); if (!top) return; void c.seen().then((l) => write(to.flatMap((row) => s.keys.flatMap((key) => { const from = l?.[top]?.[key]; return from ? [{ row, key, from, text: c.said[at(top, key)] ?? c.text(top, key) }] : [] })))) }
  useEffect(() => {
    const mine = () => { const e = document.activeElement as HTMLElement | null; return !!e?.dataset.cell && !!now.current.box.current?.contains(e) }
    const copy = (e: ClipboardEvent) => { const c = now.current, s = mine() ? range(c) : null; if (!s) return; e.preventDefault(); e.clipboardData?.setData('text/plain', toTsv(s.lines.map((r) => s.keys.map((k) => c.said[at(r, k)] ?? c.text(r, k))))) }
    const paste = (e: ClipboardEvent) => { const c = now.current, s = mine() ? range(c) : null, t = e.clipboardData?.getData('text/plain'); if (!s || !t) return; e.preventDefault(); const wide = s.g[s.r[0]]!.cells.length; void write(pasteTargets(parseTsv(t), { row: s.r[0], col: s.c[0], rows: s.lines.length, cols: s.keys.length }, { rows: s.g.length, cols: wide }).flatMap((x) => { const l = s.g[x.row]!, k = l.cells[x.col]?.dataset.cell; return k ? [{ row: l.row, key: k, text: x.text }] : [] })) }
    document.addEventListener('copy', copy); document.addEventListener('paste', paste); return () => { document.removeEventListener('copy', copy); document.removeEventListener('paste', paste) }
  }, []) // eslint-disable-line react-hooks/exhaustive-deps -- reads the latest through the ref
  const cellOf = (t: EventTarget) => { const e = (t as HTMLElement).closest<HTMLElement>('[data-cell]'), row = e?.closest<HTMLElement>('tr[data-line]')?.dataset.line; return e && row ? { row, key: e.dataset.cell! } : null }
  const keys = (e: KeyboardEvent) => {
    const x = cellOf(e.target); if (!x || !(e.target as HTMLElement).dataset.cell) return; const mod = e.ctrlKey || e.metaKey, go = ({ ArrowDown: 'down', ArrowUp: 'up', ArrowLeft: 'left', ArrowRight: 'right' } as Record<string, 'down' | 'up' | 'left' | 'right' | undefined>)[e.key]
    if (go) { e.preventDefault(); e.stopPropagation(); if (!e.shiftKey) { ch.setTo(null); step(ch, x.row, x.key, go); return } const g = cells(ch.box.current), p = spot(g, ch.to ?? x); if (!p) return; const l = g[Math.max(0, Math.min(g.length - 1, p.r + (go === 'down' ? 1 : go === 'up' ? -1 : 0)))]!, k = l.cells[Math.max(0, Math.min(l.cells.length - 1, p.c + (go === 'right' ? 1 : go === 'left' ? -1 : 0)))]?.dataset.cell; if (k) ch.setTo({ row: l.row, key: k }) }
    else if (mod && e.key.toLowerCase() === 'd') { e.preventDefault(); down() } else if (mod && e.key.toLowerCase() === 'z') { e.preventDefault(); e.stopPropagation(); (e.shiftKey ? ch.redo : ch.undo)?.() }
    else if (e.key === 'Escape' && ch.to) { e.preventDefault(); e.stopPropagation(); ch.setTo(null) } else if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); const s = range(ch); if (s) void write(s.lines.flatMap((row) => s.keys.map((key) => ({ row, key, text: '' })))) }
    else if (e.key === 'F2') { e.preventDefault(); ch.setOpen(x) } else if (e.key.length === 1 && e.key !== ' ' && !mod && !e.altKey) { e.preventDefault(); ch.setOpen({ ...x, initial: e.key }) }
  }
  const press = (e: MouseEvent) => { const x = cellOf(e.target); if (!x) return; e.stopPropagation(); ch.live(); if (e.shiftKey && ch.cur) { ch.setTo(x); return } ch.setTo(null); ch.setCur(x); ch.setOpen(x) }
  if (!ch.on) return <div className={className}>{children}</div>
  const s = ch.to ? range(ch) : null, n = s ? s.lines.length * s.keys.length : 0
  return <div data-action="reports.change.open-name" ref={ch.box as RefObject<HTMLDivElement>} data-region="reports.changeable" className={className} onPointerEnter={ch.live} onFocus={(e) => { ch.live(); const x = (e.target as HTMLElement).dataset?.cell ? cellOf(e.target) : null; if (x && (x.row !== ch.cur?.row || x.key !== ch.cur.key)) ch.setCur(x) }} onKeyDown={keys} onClick={press}>
    {children}<Bar ch={ch} n={n} down={down} />{ch.many && <Many ch={ch} onClose={() => ch.setMany(false)} />}
    {ch.left && <Dialog data-action="reports.change.left" open onOpenChange={() => ch.setLeft(null)} title="Not changed" size="sm"><ul className="grid max-h-80 gap-1.5 overflow-y-auto text-sm">{ch.left.map((l, i) => <li key={i}><span className="font-medium">{l.name}</span> <span className="text-ink-3">{ch.label(l.key)}</span><br /><span className="text-ink-2">{l.reason}</span></li>)}</ul></Dialog>}</div>
}
function Bar({ ch, n, down }: { ch: Change; n: number; down: () => void }) {
  const t = ch.ticked.size; if (!t && n < 2 && !ch.undo && !ch.redo) return null
  return <div className="no-print pointer-events-none sticky bottom-0 z-20 flex justify-center pt-1.5" onClick={(e) => e.stopPropagation()}><div role="toolbar" aria-label="Changes" className="pointer-events-auto flex max-w-full flex-wrap items-center gap-1 rounded-lg border border-line bg-surface px-2 py-1 text-sm shadow-2">
    {t > 0 && <><span aria-live="polite" className="px-1">{t} {t === 1 ? 'line' : 'lines'} ticked</span>{t < ch.rows.length && <Button data-action="reports.change.tick-all" size="xs" variant="ghost" onClick={() => ch.setTicked(new Set(ch.rows))}>All {ch.rows.length}</Button>}<Button data-action="reports.change.many" size="xs" variant="primary" icon={ListChecks} onClick={() => ch.setMany(true)}>Change a field</Button><Button data-action="reports.change.untick" size="xs" variant="ghost" onClick={() => ch.setTicked(new Set())}>Clear</Button></>}
    {!t && n > 1 && <><span aria-live="polite" className="px-1">{n} values</span><Button data-action="reports.change.fill-down" size="xs" onClick={down}>Fill down</Button></>}
    {(ch.undo || ch.redo) && <><Button data-action="reports.change.undo" size="xs" variant="ghost" icon={Undo2} disabled={!ch.undo} onClick={ch.undo}>Undo</Button><Button data-action="reports.change.redo" size="xs" variant="ghost" icon={Redo2} disabled={!ch.redo} onClick={ch.redo}>Redo</Button></>}</div></div>
}
/** The box in front of a line. */
export function Tick({ ch, row }: { ch: Change; row?: string }) {
  if (!row || !ch.on) return null; const on = ch.ticked.has(row)
  return <span className={cn('no-print mr-2 inline-flex align-middle', !on && !ch.ticked.size && 'opacity-0 group-hover/line:opacity-100 focus-within:opacity-100 pointer-coarse:opacity-100')} onClick={(e) => e.stopPropagation()}><Checkbox data-action="reports.change.tick" data-item={row} label={`Tick ${ch.name(row)}`} checked={on} onChange={(v) => { const n = new Set(ch.ticked); if (v) n.add(row); else n.delete(row); ch.setTicked(n) }} /></span>
}
/** One field for every ticked line, after saying what will happen. */
function Many({ ch, onClose }: { ch: Change; onClose: () => void }) {
  const able = ch.keys.filter(ch.can), [key, setKey] = useState<string | null>(able[0] ?? null), [pick, setPick] = useState<{ value: unknown; text?: string } | null>(null), [dry, setDry] = useState<{ n: number; same: number; left: Left[] } | null>(null), [busy, setBusy] = useState(false), rows = ch.rows.filter((r) => ch.ticked.has(r)), look = ch.look
  const one = rows.map((r) => (key ? ch.place(r, key) : null)).find((p) => !!p), spec: Spec | undefined = useQuery({ queryKey: one ? specKey(one.table, one.field) : ['changeable', 'spec', 'none'], enabled: !!one, staleTime: 60_000, queryFn: () => ch.load(one!) }).data
  const wants = (v: { value: unknown; text?: string }) => rows.flatMap((row): Want[] => { const p = ch.place(row, key!), h = look?.[row]?.[key!]; return p && h && p.table === one?.table ? [{ row, key: key!, at: p, value: v.value, was: h.value, text: v.text }] : [] })
  const test = async (v: { value: unknown; text?: string }) => {
    setPick(v); setDry(null); setBusy(true); const l = wants(v), out = { n: 0, same: 0, left: rows.filter((r) => !l.some((w) => w.row === r)).map((r): Left => ({ name: ch.name(r), key: key!, reason: 'It has no such value to change' })) }
    try { for (const c of calls(l)) { const o = await send(c, ch.within, true); out.n += o.changed.length; out.same += o.unchanged; out.left.push(...o.left.map((x) => ({ name: ch.name(linesOf(l, c.table, x.id)[0]?.row ?? ''), key: key!, reason: x.reason }))) } setDry(out) } catch (e) { toast.error((e as Error).message); setPick(null) } finally { setBusy(false) }
  }
  return <Dialog data-action="reports.change.many-dialog" open onOpenChange={onClose} title={`Change ${rows.length} ${rows.length === 1 ? 'line' : 'lines'}`} footer={<><Button data-action="reports.change.many-cancel" onClick={onClose}>Cancel</Button><Button data-action="reports.change.many-save" variant="primary" disabled={!dry?.n} loading={busy} onClick={() => { void ch.save(wants(pick!)); ch.setTicked(new Set()); onClose() }}>{dry?.n ? `Change ${dry.n} ${dry.n === 1 ? 'record' : 'records'}` : 'Change'}</Button></>}><div className="grid gap-4" onClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()}>
    <div className="grid gap-1.5"><p className="text-sm font-medium text-ink-2">Field</p><Select data-action="reports.change.field" aria-label="Field" value={key} options={able.map((k) => ({ value: k, label: ch.label(k) }))} onChange={(v) => { if (v) { setKey(v); setPick(null); setDry(null) } }} /></div>
    <div className="grid gap-1.5"><p className="text-sm font-medium text-ink-2">New value</p>{pick ? <div className="flex items-center gap-2 text-sm"><span className="font-medium">{pick.value === null ? 'Empty' : pick.text || String(pick.value)}</span><Button data-action="reports.change.other-value" size="xs" variant="ghost" onClick={() => { setPick(null); setDry(null) }}>Choose another</Button></div> : spec ? <div key={key} className={cn(!TYPED.includes(spec.kind) && 'rounded-lg border border-line p-2')}><Picked spec={spec} value={undefined} name={ch.label(key!)} onDone={(v, t) => { if (v !== undefined) void test({ value: v, text: t }) }} onCancel={() => {}} /></div> : <Skeleton className="h-9" />}</div>
    {dry && <div aria-live="polite" className="grid gap-1 text-sm"><p>{dry.n} {dry.n === 1 ? 'record changes' : 'records change'}{dry.same ? `, ${dry.same} ${dry.same === 1 ? 'has' : 'have'} this value already` : ''}{dry.left.length ? `, ${dry.left.length} can’t be changed` : ''}.</p>{dry.left.length > 0 && <ul className="max-h-40 overflow-y-auto text-ink-2">{dry.left.slice(0, 50).map((l, i) => <li key={i}><span className="text-ink">{l.name}</span>: {l.reason}</li>)}</ul>}</div>}</div></Dialog>
}

/** Lines that were changed here and no longer fit the filter stay until they are taken out. */
export function useStay<T>(rows: T[], id: (r: T) => string | undefined, touched: ReadonlySet<string>): { rows: T[]; gone: Set<string> } {
  const [last, setLast] = useState(rows), now = useMemo(() => stay(last, rows, id, touched), [last, rows, touched]) // eslint-disable-line react-hooks/exhaustive-deps -- `id` reads the row alone
  if (last !== now.rows && (last.length !== now.rows.length || now.rows.some((r, i) => r !== last[i]))) setLast(now.rows); return now
}
export const Gone = () => <span title="It no longer fits the filter. It goes with the next refresh" className="ml-1.5 inline-block size-1.5 rounded-full bg-warn align-middle"><span className="sr-only">No longer fits the filter</span></span>

/** In a column's menu while the report is being made: whether people may change it here, or why nobody can. */
function ColumnRule({ ch, k }: { ch: Change; k: string }) {
  const f = ch.fields[k], set = ch.setRule, r = ch.rule; if (!set || !f) return null; const able = ch.keys.filter((x) => ch.fields[x]?.can), on = !!r?.on && (!r.fields?.length || r.fields.includes(k))
  if (!f.can) return <p data-item="not-changeable" className="border-b border-line pb-2 text-xs text-ink-2">Can’t be changed here: {f.why}</p>
  return <label className="flex items-center gap-2 border-b border-line pb-2"><Checkbox data-action="reports.change.column" data-item={k} label={`Let people change ${ch.label(k)} here`} checked={on} onChange={(v) => { const now = r?.on ? (r.fields?.length ? r.fields : able) : [], next = v ? [...now, k] : now.filter((x) => x !== k); set(next.length ? { on: true, fields: next } : undefined) }} />Let people change it here</label>
}

export type Lines = NonNullable<ComponentProps<typeof DataTable>['lines']>
/** The same for every table made of `DataTable`. */
export function useLines({ cols, rows, id, word, linked, look }: { cols: Col[]; rows: Datum[]; id: (r: Datum) => string | undefined; word: (c: Col, r: Datum) => string; /** Cells that open the record. */ linked: (c: Col, r: Datum) => boolean; look?: Look }): { rows: Datum[]; lines?: Lines } {
  const [touched, setTouched] = useState<ReadonlySet<string>>(new Set()), kept = useStay(rows, id, touched), by = new Map(kept.rows.map((r) => [id(r) ?? '', r])), col = new Map(cols.map((c) => [c.key, c])), names = new Map(look?.columns?.map((c) => [c.key, c.label])), list = kept.rows.flatMap((r) => id(r) ?? [])
  const ch = useChange({ keys: cols.map((c) => c.key), rows: list, name: (r) => { const x = by.get(r); return x && cols[0] ? word(cols[0], x) : 'this line' }, text: (r, k) => { const x = by.get(r), c = col.get(k); return x && c ? word(c, x).replace(/^–$/, '') : '' }, label: (k) => names.get(k) || col.get(k)?.label || k })
  if (ch.touched !== touched) setTouched(ch.touched)
  if (!ch.on) return { rows: kept.rows, lines: ch.fields && Object.keys(ch.fields).length ? { id, lead: () => null, cell: (_c, _r, face) => face, why: ch.why, head: (c) => <ColumnRule ch={ch} k={c.key} />, box: (t) => t } : undefined }
  return { rows: kept.rows, lines: { id, lead: (r) => <Tick ch={ch} row={id(r)} />, why: ch.why, head: (c) => <ColumnRule ch={ch} k={c.key} />, aside: (r) => kept.gone.has(id(r) ?? ''), box: (t) => <ChangeBox ch={ch} className="relative flex h-full min-h-0 flex-col [&>div:first-child]:flex-1">{t}</ChangeBox>, cell: (c, r, face) => <><ChangeCell ch={ch} row={id(r)} k={c.key} num={c.numeric} link={linked(c, r)}>{face}</ChangeCell>{c.key === cols[0]?.key && kept.gone.has(id(r) ?? '') && <Gone />}</> } }
}
