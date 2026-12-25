'use client'
/** Read-only rendering of any cell. Cheap enough to draw hundreds at a time; everything interactive is in cell.tsx. */
import { CalendarRange, Check, File as FileIcon, FileText, Link2, MapPin, Paperclip, Play, Star, ThumbsUp } from 'lucide-react'
import type { CSSProperties } from 'react'
import { asDeps, asLink, asList, asPeople, cellText, flag, isEmpty, options, optionOf } from '@/lib/boards/cells'
import { diffDays, today, type DateRange } from '@/lib/boards/dates'
import type { Column, PersonRef } from '@/lib/boards/types'
import { useSchema } from '@/lib/data'
import { cn } from '@/lib/format'
import { recordUrl } from '@/lib/record-url'
import { useOpen } from '@/components/shell/panes'
import { Icon } from '@/components/icon'
import { Avatar, Meter, Pill } from '@/components/ui'
import { person, useBoard } from './context'

export function People({ value, size = 22, max = 3, names }: { value: PersonRef[]; size?: number; max?: number; names?: boolean }) {
  const b = useBoard(); if (!value.length) return null
  if (names && value.length === 1) { const p = person(b, value[0]!); return <span className="flex min-w-0 items-center gap-1.5"><Avatar name={p.name} src={p.avatar} color={p.color} size={size} className={p.kind === 'team' ? 'rounded-md!' : ''} /><span className="truncate">{p.name}</span></span> }
  return <span className="flex items-center -space-x-1">{value.slice(0, max).map((x) => { const p = person(b, x); return <Avatar key={x.id} name={p.name} src={p.avatar} color={p.color} size={size} className={cn('ring-2 ring-surface', p.kind === 'team' && 'rounded-md!')} /> })}{value.length > max && <span className="pl-2 text-xs text-ink-3">+{value.length - max}</span>}</span>
}
/** A linked record. Clicking it opens the record beside this page; clicking next to it still edits the cell. */
function Linked({ list }: { list: { id: string; label: string; at: string | null }[] }) {
  const { shared } = useBoard(), open = useOpen(), all = useSchema().data?.resources, to = (o: { id: string; at: string | null }) => (o.at ? recordUrl(o.at, o.id, all) : null)
  return <span className="flex min-w-0 gap-1 overflow-hidden">{list.map((o) => shared || !to(o) ? <Pill key={o.id} title={o.label}>{o.label}</Pill> : <button key={o.id} data-item={o.id} type="button" data-action="boards.cell-view.open-linked" data-value={o.id} tabIndex={-1} title={`Open ${o.label} beside`} onClick={(e) => { e.stopPropagation(); open.beside(to(o)!, o.label) }} className="min-w-0 max-w-full shrink-0 rounded hover:ring-1 hover:ring-line-strong focus-visible:ring-1"><Pill>{o.label}</Pill></button>)}</span>
}
const Pills = ({ list }: { list: { id: string; label: string; color?: string }[] }) => <span className="flex min-w-0 gap-1 overflow-hidden">{list.map((o) => <Pill key={o.id} color={o.color} title={o.label}>{o.label}</Pill>)}</span>
export const isRight = (c: Column) => c.type === 'number' || c.type === 'rollup' || c.type === 'auto_number'

/** `wide` fills the cell with the status colour, as in the table. */
export function CellView({ col, value, wide, done, names = false }: { col: Column; value: unknown; wide?: boolean; done?: boolean; names?: boolean }) {
  const b = useBoard(), n = b.names
  if (col.type === 'button') return <span className="pill border border-line-strong bg-surface! text-ink!" style={col.settings.color ? { '--c': col.settings.color } as CSSProperties : undefined}>{col.settings.color && <span className="size-2 rounded-full bg-(--c)" />}{col.settings.label || col.name}</span>
  if (col.type === 'checkbox') return <span role="img" aria-label={value ? 'Checked' : 'Not checked'} className={cn('grid size-4 place-items-center rounded-[4px] border', value ? 'border-accent bg-accent text-on-accent' : 'border-line-strong')}>{!!value && <Check className="size-3" strokeWidth={3.5} />}</span>
  if (col.type === 'rating' && !isEmpty(value)) { const max = Math.min(10, col.settings.max ?? 5); return <span role="img" aria-label={`${Number(value)} of ${max}`} className="flex">{Array.from({ length: max }, (_, i) => <Star key={i} className={cn('size-3.5', i < Number(value) ? 'fill-[#d9a400] text-[#d9a400]' : 'text-line-strong')} />)}</span> }
  if (isEmpty(value)) return null
  const text = cellText(col, value, n)
  switch (col.type) {
    case 'status': { const o = optionOf(col, value); return o ? wide ? <span className="pill h-full! w-full! justify-center rounded-none! px-2!" style={{ '--c': o.color } as CSSProperties}><span className="truncate">{o.label}</span></span> : <Pill color={o.color}>{o.label}</Pill> : null }
    case 'dropdown': return <Pills list={asList(value).flatMap((id) => { const o = options(col).find((x) => x.id === id); return o ? [o] : [] })} />
    case 'tags': return <Pills list={asList(value).flatMap((id) => { const t = n.tags.get(id); const o = t ? { id, label: t.name, color: t.color } : optionOf(col, id); return o ? [o] : [] })} />
    case 'people': return <People value={asPeople(value)} names={names} />
    case 'vote': return <span className="flex items-center gap-1 text-ink-2"><ThumbsUp className={cn('size-3.5', b.me && asList(value).includes(b.me) && 'fill-accent text-accent')} />{text}</span>
    case 'progress': { const p = Math.min(100, Math.max(0, Number(value))); return <span className="flex w-full items-center gap-2"><Meter value={p} label={col.name} /><span className="w-9 shrink-0 text-right text-xs text-ink-2">{text}</span></span> }
    case 'date': { const d = (value as { date?: string }).date, late = !!d && !done && d < today(); return <span className={cn('truncate', late && 'font-medium text-danger')} title={late ? `${text} (overdue)` : text}>{text}</span> }
    case 'timeline': { const r = value as DateRange; if (!r.start) return null; const len = diffDays(r.start, r.end) + 1, gone = Math.min(100, Math.max(0, ((diffDays(r.start, today()) + 1) / len) * 100)); return <span title={`${text}, ${len} ${len === 1 ? 'day' : 'days'}`} className="relative flex h-5.5 w-full items-center justify-center overflow-hidden rounded-full bg-sunken text-xs font-medium"><span className="absolute inset-y-0 left-0 bg-accent-soft" style={{ width: `${gone}%` }} /><span className="relative truncate px-2">{text}</span></span> }
    case 'week': return <span className="flex min-w-0 items-center gap-1.5"><CalendarRange className="size-3.5 shrink-0 text-ink-3" /><span className="truncate">{text}</span></span>
    case 'email': case 'phone': case 'link': { const l = asLink(col.type, value); return l ? <a data-action="boards.cell-view.link" href={l.href || undefined} target={col.type === 'link' ? '_blank' : undefined} rel="noopener noreferrer" onClick={(e) => e.stopPropagation()} className="truncate link">{l.text.replace(/^https?:\/\/(www\.)?/, '')}</a> : null }
    case 'country': return <span className="truncate"><span aria-hidden>{flag(String(value))}</span> {text}</span>
    case 'color': return <span className="flex items-center gap-2"><span className="size-4 rounded border border-line-strong" style={{ background: String(value) }} /><span className="font-mono text-xs">{String(value)}</span></span>
    case 'location': return <span className="flex min-w-0 items-center gap-1"><MapPin className="size-3.5 shrink-0 text-ink-3" /><span className="truncate">{text}</span></span>
    case 'relation': case 'record': return <Linked list={asList(value).map((id) => ({ id, label: n.labels.get(id) ?? 'Untitled', at: !n.labels.has(id) ? null : col.type === 'relation' ? 'item' : col.settings.resource ?? null }))} />
    case 'dependency': { const d = asDeps(value); return <span className="flex min-w-0 gap-1 overflow-hidden">{d.map((x) => <Pill key={x.id}><Link2 className="mr-1 inline size-3" />{n.labels.get(x.id) ?? 'Item'}{x.type !== 'FS' || x.lag ? ` · ${x.type}${x.lag ? ` ${x.lag > 0 ? '+' : ''}${x.lag}d` : ''}` : ''}</Pill>)}</span> }
    case 'doc': return <span className="flex min-w-0 items-center gap-1.5 text-accent"><FileText className="size-3.5 shrink-0" /><span className="truncate">{text}</span></span>
    case 'file': { const l = Array.isArray(value) ? value as { id: string; name: string; mime: string }[] : []; return <span className="flex items-center gap-1">{l.slice(0, 4).map((f) => f.mime?.startsWith('image/') && !b.shared ? <img key={f.id} src={`/api/v1/files/${f.id}/content`} alt={f.name} loading="lazy" className="size-6 rounded border border-line object-cover" /> /* eslint-disable-line @next/next/no-img-element */ : <FileIcon key={f.id} aria-label={f.name} className="size-4.5 text-ink-3" />)}{l.length > 4 && <span className="text-xs text-ink-3">+{l.length - 4}</span>}{!l.length && <Paperclip className="size-4 text-ink-3" />}</span> }
    case 'time_tracking': return <span className="flex items-center gap-1.5 font-mono text-xs">{(value as { running?: boolean }).running && <Play className="size-3 animate-pulse fill-accent text-accent" />}{text}</span>
    case 'mirror': case 'rollup': case 'formula': { if (typeof value === 'object' && value && 'error' in value) return <span className="truncate text-danger" title={String(value.error)}>Error</span>; if (Array.isArray(value) && value.length && value.every((x) => typeof x === 'object' && (x?.item_id || x?.record_id) && !x.color)) return <Linked list={value.map((x) => ({ id: x.item_id ?? x.record_id, label: String(x.text ?? x.value ?? ''), at: x.item_id ? 'item' : x.resource }))} />; if (Array.isArray(value) && value.some((x) => typeof x === 'object' && x?.color)) return <Pills list={value.map((x, i) => ({ id: String(i), label: String(x.text ?? x.value ?? ''), color: x.color }))} />; return <span className="truncate text-ink-2" title={text}>{text}</span> }
    case 'item_id': case 'auto_number': return <span className="truncate font-mono text-xs text-ink-2">{text}</span>
    default: return <span className="truncate" title={text}>{text}</span>
  }
}
export const TypeIcon = ({ name, className }: { name?: string; className?: string }) => <Icon name={name} className={cn('size-4 shrink-0 text-ink-3', className)} />
