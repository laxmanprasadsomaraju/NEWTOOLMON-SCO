'use client'
/** The fields of a table, and through its links those of the tables behind it. For adding to a report, a filter or a list of records. */
import { useDraggable } from '@dnd-kit/core'
import { useQueries } from '@tanstack/react-query'
import { Calendar, Check, ChevronRight, CircleDot, Hash, Link2, ListChecks, Sigma, Tags, ToggleLeft, Type, UserRound, type LucideIcon } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'
import { api, qs } from '@/lib/api'
import type { AskField } from '@/lib/ask'
import { cn } from '@/lib/format'
import { Popover, SearchInput, Skeleton } from '@/components/ui'

const ICON: Record<string, LucideIcon> = { text: Type, number: Hash, date: Calendar, yes_no: ToggleLeft, option: CircleDot, person: UserRound, record: Link2, list: Tags }
export const FieldIcon = ({ kind, className }: { kind: string; className?: string }) => { const I = ICON[kind] ?? ListChecks; return <I aria-hidden className={cn('size-4 shrink-0 text-ink-3', className)} /> }
type Answer = { source: string; via: string | null; table: string; label?: string; fields: AskField[] }
/** Fields of a source and of every table the given links lead to. */
export function useAskFields(source: string | null | undefined, vias: string[] = []) {
  const want = source ? ['', ...new Set(vias)] : [], l = useQueries({ queries: want.map((via) => ({ queryKey: ['query', 'fields', source, via], staleTime: 300_000, retry: false, queryFn: () => api.get<Answer>(`/query/fields${qs({ source: source!, via: via || undefined })}`) })) }), sign = l.map((q) => q.dataUpdatedAt).join()
  // eslint-disable-next-line react-hooks/exhaustive-deps -- the answers change when they were loaded again
  return useMemo(() => { const fields = l.flatMap((q) => q.data?.fields ?? []), by = new Map(fields.map((f) => [f.key, f])); return { fields, find: (k?: string) => (k ? by.get(k) : undefined), ready: l.every((q) => !q.isPending), error: l[0]?.error ?? null } }, [sign, source, want.length])
}
export type TreeProps = { source: string; onPick: (f: AskField) => void; /** Marked as already in use. */ used?: (key: string) => boolean; only?: (f: AskField) => boolean; drag?: boolean; /** Above the fields, such as the count of records. */ top?: (q: string) => ReactNode; className?: string }
const fits = (f: AskField, q: string) => `${f.label} ${f.name}`.toLowerCase().includes(q)
export function FieldTree({ className, top, ...p }: TreeProps) {
  const [q, setQ] = useState(''), text = q.trim().toLowerCase()
  return <div className={cn('grid min-h-0 grid-rows-[auto_minmax(0,1fr)] gap-2', className)}><SearchInput data-action="reports.fields.search" className="w-full" placeholder="Find a field" value={q} onChange={setQ} /><div className="overflow-y-auto overscroll-contain" role="group" aria-label="Fields">{top?.(text)}<Level {...p} via="" q={text} deep={0} /></div></div>
}
function Level({ via, q, deep, ...p }: Omit<TreeProps, 'top' | 'className'> & { via: string; q: string; deep: number }) {
  const { fields, ready } = useAskFields(p.source, via ? [via] : []), mine = fields.filter((f) => (via ? f.key.startsWith(`${via}.`) && !f.key.slice(via.length + 1).replace(/^(custom|formula)\./, '').includes('.') : !f.key.replace(/^custom\./, '').includes('.'))), [open, setOpen] = useState<string[]>([])
  if (!ready) return <div className="grid gap-1.5 py-1" style={{ paddingLeft: deep * 14 }}><Skeleton className="h-6" /><Skeleton className="h-6" /><Skeleton className="h-6" /></div>
  const seen = mine.filter((f) => (!q || fits(f, q)) && (!p.only || p.only(f))), leads = mine.filter((f) => f.link), Row = p.drag ? Dragged : Plain
  return <ul className="grid">{mine.filter((f) => seen.includes(f) || leads.includes(f)).map((f) => { const show = seen.includes(f), searching = q.length > 1 && deep < 2, on = open.includes(f.key) || (searching && !show)
    return <li key={f.key} data-item={f.key}>{(show || (!q && f.link)) && <div className="flex items-center" style={{ paddingLeft: deep * 14 }}><Row f={f} pick={p.onPick} used={!!p.used?.(f.key)} off={!show} />{f.link && !q && <button type="button" data-action="reports.fields.open-link" data-item={f.key} aria-expanded={on} aria-label={`Fields of ${f.link.label.toLowerCase()} behind ${f.name}`} title={`Fields of ${f.name.toLowerCase()}`} onClick={() => setOpen((l) => (l.includes(f.key) ? l.filter((x) => x !== f.key) : [...l, f.key]))} className="grid size-7.5 shrink-0 place-items-center rounded-md text-ink-3 hover:bg-hover hover:text-ink pointer-coarse:size-10"><ChevronRight className={cn('size-4 transition-transform', on && 'rotate-90')} /></button>}</div>}
      {f.link && (on || (searching && show)) && <Level {...p} via={f.key} q={q} deep={q ? 0 : deep + 1} />}</li> })}{!q && !mine.length && <li className="px-1.5 py-1 text-sm text-ink-3">No fields here</li>}</ul>
}
type RowProps = { f: AskField; pick: (f: AskField) => void; used: boolean; off?: boolean; drag?: ReturnType<typeof useDraggable> }
function Plain({ f, pick, used, off, drag }: RowProps) {
  return <button type="button" ref={drag?.setNodeRef} {...drag?.attributes} {...drag?.listeners} role={undefined} tabIndex={0} aria-disabled={off || undefined} aria-pressed={used} data-action="reports.fields.add" data-item={f.key} title={drag ? `${f.label}. Press to add, or drag it` : f.label} onClick={() => !off && pick(f)} className={cn('flex h-7.5 min-w-0 flex-1 items-center gap-2 rounded-md px-1.5 text-left text-sm hover:bg-hover pointer-coarse:h-10', drag?.isDragging && 'opacity-40', off && 'text-ink-3')}><FieldIcon kind={f.kind} /><span className="min-w-0 flex-1 truncate">{f.key.includes('.') && f.label !== f.name ? <Path f={f} /> : f.name}</span>{used && <Check aria-hidden className="size-3.5 shrink-0 text-ink-3" />}</button>
}
const Path = ({ f }: { f: AskField }) => <>{f.name}<span className="sr-only">, {f.label}</span></>
function Dragged(p: RowProps) { const drag = useDraggable({ id: `field:${p.f.key}`, data: { field: p.f }, disabled: p.off }); return <Plain {...p} drag={drag} /> }

/** The count of records, which is no field but is added like one. */
export function CountRow({ onPick, used, q }: { onPick: () => void; used: boolean; q: string }) { return 'how many records'.includes(q) ? <button type="button" data-action="reports.fields.add-count" aria-pressed={used} onClick={onPick} className="flex h-7.5 w-full items-center gap-2 rounded-md px-1.5 text-left text-sm hover:bg-hover pointer-coarse:h-10"><Sigma aria-hidden className="size-4 shrink-0 text-ink-3" /><span className="flex-1">How many</span>{used && <Check aria-hidden className="size-3.5 text-ink-3" />}</button> : null }
/** A button that opens the fields to choose one. */
export function FieldPick({ source, label, value, onPick, only, className, 'data-action': id, children }: { source: string; label: string; value?: string; onPick: (f: AskField) => void; only?: (f: AskField) => boolean; className?: string; 'data-action': string; children?: ReactNode }) {
  const [open, setOpen] = useState(false)
  return <Popover open={open} onOpenChange={setOpen} className="w-72 p-2" trigger={children ?? <button type="button" data-action={id} aria-label={label} className={cn('field flex h-8 items-center text-left', className)}><span className={cn('truncate', !value && 'text-ink-3')}>{value ?? label}</span></button>}><FieldTree source={source} only={only} className="h-80" onPick={(f) => { onPick(f); setOpen(false) }} /></Popover>
}
