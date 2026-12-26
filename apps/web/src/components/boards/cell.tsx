'use client'
/**
 * One editable cell. The table drives `editing` itself (keyboard); the item panel and cards let it manage its own.
 * Typed values edit in place, picked values in a popover, and one-click values (checkbox, stars, votes) act at once.
 */
import { Play, Square, Star, ThumbsUp } from 'lucide-react'
import { Popover as RPopover } from 'radix-ui'
import { memo, useEffect, useRef, useState, type ReactNode } from 'react'
import { asLink, asList, cellText, COMPUTED, copyText, countries, flag, isEmpty, parseCell, valueOf } from '@/lib/boards/cells'
import { addDays, addMonths, fmtDay, isoWeek, parseTime, startOfWeek, today, type DateRange } from '@/lib/boards/dates'
import type { Column, Item } from '@/lib/boards/types'
import { useCan } from '@/lib/data'
import { cn, hm } from '@/lib/format'
import { Button, Checkbox, Input, OptionList, Switch, Textarea } from '@/components/ui'
import { CellView } from './cell-view'
import { useBoard } from './context'
import { Calendar, DateInput } from './date-picker'
import { FileList } from './files'
import { OptionPicker, Swatches } from './option-editor'
import { DependencyPicker, DocPicker, LocationEditor, PeoplePicker, RecordPicker, RelationPicker, TagPicker } from './pickers'

export const INLINE = new Set(['text', 'number', 'progress', 'email', 'phone', 'hour'])
/** Computed columns have nothing to edit; files and tracked time open their own panel. */
export const opensEditor = (c: Column) => !COMPUTED.has(c.type) || c.type === 'file' || c.type === 'time_tracking'
export type CellProps = { col: Column; item: Item; editing?: boolean; initial?: string; onEditing?: (v: boolean, move?: 'down' | 'right' | 'left') => void; readOnly?: boolean; variant?: 'grid' | 'field'; done?: boolean; tall?: boolean }

export const Cell = memo(function Cell({ col, item, editing, initial, onEditing, readOnly, variant = 'field', done, tall }: CellProps) {
  const { act, can, me, names, hoursPerDay } = useBoard(), [own, setOwn] = useState(false), open = editing ?? own, grid = variant === 'grid', value = valueOf(item, col), locked = readOnly || !can.items || (col.locked && !can.manage) || item.id.startsWith('tmp-')
  const set = (v: unknown) => void act.set(item, col.key, v), setOpen = (v: boolean, move?: 'down' | 'right' | 'left') => (onEditing ? onEditing(v, move) : setOwn(v))
  const box = cn('relative flex min-w-0 items-center text-sm', grid ? cn('h-full w-full px-2', col.type === 'status' && 'p-0', (col.type === 'checkbox' || col.type === 'rating') && 'justify-center', col.type === 'number' && 'justify-end') : 'min-h-8 w-full rounded-md px-2 py-1')
  const label = `${col.name}: ${cellText(col, value, names) || 'empty'}`

  if (col.type === 'checkbox') return <div className={box}><Checkbox data-action="boards.cell.on" checked={!!value} disabled={locked} label={`${col.name}, ${item.name}`} onChange={(v) => set(v || null)} /></div>
  if (col.type === 'button') return <div className={box}><button data-action="boards.cell.press" type="button" disabled={locked} onClick={() => void act.press(item, col.key)} className="min-w-0 max-w-full transition-transform active:scale-95 disabled:opacity-50"><CellView col={col} value={null} /></button></div>
  if (col.type === 'rating') { const max = Math.min(10, col.settings.max ?? 5), cur = Number(value) || 0; return <div className={box} role="radiogroup" aria-label={label}>{Array.from({ length: max }, (_, i) => <button data-action="boards.cell.of" type="button" role="radio" aria-checked={cur === i + 1} key={i} disabled={locked} tabIndex={grid ? -1 : 0} aria-label={`${i + 1} of ${max}`} onClick={() => set(cur === i + 1 ? null : i + 1)} className="p-px"><Star className={cn('size-4', i < cur ? 'fill-[#d9a400] text-[#d9a400]' : 'text-line-strong hover:text-ink-3')} /></button>)}</div> }
  if (col.type === 'vote') { const l = asList(value), on = !!me && l.includes(me); return <div className={box}><button data-action="boards.cell.so-far" type="button" disabled={locked || !me} aria-pressed={on} aria-label={`${on ? 'Remove your vote' : 'Vote'}, ${l.length} so far`} title={l.map((x) => names.users.get(x)).filter(Boolean).join(', ')} onClick={() => { const n = on ? l.filter((x) => x !== me) : [...l, me!]; set(n.length ? n : null) }} className={cn('flex h-6 items-center gap-1.5 rounded-full px-2 text-sm hover:bg-hover', on ? 'text-accent' : 'text-ink-2')}><ThumbsUp className={cn('size-3.5', on && 'fill-accent')} />{l.length || ''}</button></div> }

  const editable = !locked && opensEditor(col)
  if (open && editable && INLINE.has(col.type)) return <div className={cn(box, grid && 'p-0')}><InlineEditor col={col} value={value} initial={initial} onDone={(v, move) => { if (v !== undefined) set(v); setOpen(false, move) }} grid={grid} /></div>
  const view = <CellView col={col} value={value} wide={grid} done={done} names={!grid} />, empty = isEmpty(value)
  const face = <div data-action="boards.cell.edit" data-field={col.key} className={cn(box, tall && col.type === 'long_text' && 'line-clamp-3 items-start whitespace-pre-wrap', editable && !grid && 'cursor-pointer hover:bg-hover', open && !grid && 'bg-hover')} {...(grid ? {} : editable ? { role: 'button', tabIndex: 0, 'aria-label': label, 'aria-haspopup': 'dialog' as const, onClick: (e: React.MouseEvent) => { if (!(e.target as HTMLElement).closest('a,button')) setOpen(true) }, onKeyDown: (e: React.KeyboardEvent) => { if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); setOpen(true) } } } : {})}>
    {empty ? !grid && <span className="text-ink-3">{editable ? 'Empty' : '–'}</span> : view}
    {col.type === 'time_tracking' && !locked && <TimerButton item={item} running={!!(value as { running?: boolean } | null)?.running} />}
  </div>
  if (!editable) return face
  // Mounting hundreds of popover roots would cost more than the cells themselves.
  if (!open) return face
  return <RPopover.Root open onOpenChange={(v) => !v && setOpen(false)}><RPopover.Anchor asChild>{face}</RPopover.Anchor><RPopover.Portal><RPopover.Content align="start" sideOffset={3} collisionPadding={8} aria-label={`Edit ${col.name}`} onCloseAutoFocus={(e) => { if (grid) e.preventDefault() }} onKeyDown={(e) => { if (grid && e.key === 'Tab' && ['status', 'dropdown', 'people', 'tags'].includes(col.type)) { e.preventDefault(); setOpen(false, e.shiftKey ? 'left' : 'right') } }} className={cn('z-[60] max-h-[var(--radix-popover-content-available-height)] overflow-y-auto rounded-lg border border-line bg-raised p-2 shadow-2 outline-none animate-in', ['date', 'timeline', 'week'].includes(col.type) ? 'w-auto' : col.type === 'long_text' || col.type === 'file' ? 'w-96 max-w-[95vw]' : 'w-72')}>
    <PopEditor col={col} item={item} value={value} initial={initial} set={set} close={() => setOpen(false)} hoursPerDay={hoursPerDay} />
  </RPopover.Content></RPopover.Portal></RPopover.Root>
})

function TimerButton({ item, running }: { item: Item; running: boolean }) { const { act } = useBoard(), logs = useCan()('time', true), [busy, setBusy] = useState(false); if (!logs) return null; return <button data-action="boards.cell.stop-timer" type="button" disabled={busy} aria-label={running ? 'Stop timer' : 'Start timer'} onClick={(e) => { e.stopPropagation(); setBusy(true); void act.timer(item, !running).finally(() => setBusy(false)) }} className={cn('ml-auto grid size-5.5 shrink-0 place-items-center rounded-full', running ? 'bg-accent text-on-accent' : 'text-ink-3 hover:bg-hover hover:text-accent')}>{running ? <Square className="size-2.5 fill-current" /> : <Play className="size-3 fill-current" />}</button> }

/** `onDone(undefined)` means "leave the value alone". */
function InlineEditor({ col, value, initial, onDone, grid }: { col: Column; value: unknown; initial?: string; onDone: (v: unknown | undefined, move?: 'down' | 'right' | 'left') => void; grid: boolean }) {
  const { names } = useBoard(), start = col.type === 'email' || col.type === 'phone' ? asLink(col.type, value)?.href.replace(/^(mailto|tel):/, '') ?? '' : copyText(col, value, names), [t, setT] = useState(initial ?? start), [bad, setBad] = useState(false), ref = useRef<HTMLInputElement>(null), over = useRef(false)
  useEffect(() => { ref.current?.focus(); if (initial === undefined) ref.current?.select() }, [initial])
  const finish = (move?: 'down' | 'right' | 'left', force = false) => { if (over.current) return; if (t === start) { over.current = true; onDone(undefined, move); return } const r = parseCell(col, t, names); if (r.ok || force) { over.current = true; onDone(r.ok ? r.value : undefined, move) } else setBad(true) }
  return <Input data-action="boards.cell.bad" ref={ref} value={t} aria-label={col.name} aria-invalid={bad} title={bad ? { number: 'Enter a number', progress: 'Enter 0 to 100', email: 'Enter an email address', phone: 'Enter a phone number', hour: 'Enter a time such as 14:30' }[col.type as 'number'] : undefined} inputMode={col.type === 'number' || col.type === 'progress' ? 'decimal' : undefined} onChange={(e) => { setT(e.target.value); setBad(false) }} onBlur={() => finish(undefined, true)} onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); finish('down') } else if (e.key === 'Tab' && grid) { e.preventDefault(); finish(e.shiftKey ? 'left' : 'right') } else if (e.key === 'Escape') { e.preventDefault(); over.current = true; onDone(undefined) } }} className={cn(grid ? 'h-full rounded-none border-0 px-2' : 'h-8 px-2', col.type === 'number' && grid && 'text-right', bad && 'outline-danger!')} />
}

export function PopEditor({ col, item, value, initial, set, close, hoursPerDay }: { col: Column; item: Item; value: unknown; initial?: string; set: (v: unknown) => void; close: () => void; hoursPerDay: number }): ReactNode {
  const done = (v: unknown) => { set(v); close() }
  switch (col.type) {
    case 'status': return <OptionPicker col={col} value={value} multiple={false} onPick={set} onClose={close} />
    case 'dropdown': return <OptionPicker col={col} value={value} multiple={!!col.settings.multiple} onPick={set} onClose={close} />
    case 'tags': return <TagPicker value={value} onPick={set} />
    case 'people': return <PeoplePicker value={value} onPick={set} />
    case 'date': return <DateEditor value={value as { date: string; time?: string } | null} onSet={set} close={close} withTime={!!col.settings.with_time} />
    case 'timeline': return <RangeEditor value={value as DateRange | null} onSet={set} close={close} />
    case 'week': return <WeekEditor value={value as DateRange | null} onSet={done} />
    case 'long_text': return <LongEditor value={initial ?? String(value ?? '')} onSave={(v) => done(v || null)} label={col.name} />
    case 'link': return <LinkEditor value={value} onSave={done} />
    case 'country': return <Clearable value={value} onClear={() => done(null)}><OptionList data-action="boards.cell.option-list" search value={value ? [String(value)] : []} options={countries().map((c) => ({ value: c.code, label: `${flag(c.code)} ${c.name}` }))} onPick={done} /></Clearable>
    case 'timezone': return <Clearable value={value} onClear={() => done(null)}><OptionList data-action="boards.cell.pop-editor.option-list" search value={value ? [String(value)] : []} options={zones()} onPick={done} /></Clearable>
    case 'color': return <Clearable value={value} onClear={() => done(null)}><Swatches value={value ? String(value) : undefined} onPick={set} /></Clearable>
    case 'location': return <LocationEditor value={value as { address?: string } | null} onSave={done} />
    case 'relation': return <RelationPicker col={col} value={value} itemId={item.id} onPick={set} />
    case 'record': return <RecordPicker col={col} value={value} onPick={set} />
    case 'dependency': return <DependencyPicker value={value} itemId={item.id} onPick={set} />
    case 'doc': return <DocPicker value={value} item={item} onPick={set} />
    case 'file': return <FileList itemId={item.id} column={col.key} compact />
    case 'time_tracking': return <TimeSummary value={value} hoursPerDay={hoursPerDay} item={item} />
    default: return null
  }
}
let zoneList: { value: string; label: string; hint: string }[] | undefined
const zones = () => (zoneList ??= ['UTC', ...Intl.supportedValuesOf('timeZone').filter((z) => z !== 'UTC')].map((z) => ({ value: z, label: z.replace(/_/g, ' '), hint: new Intl.DateTimeFormat(undefined, { timeZone: z, hour: '2-digit', minute: '2-digit' }).format(new Date()) })))
const Clearable = ({ value, onClear, children }: { value: unknown; onClear: () => void; children: ReactNode }) => <div>{children}{!isEmpty(value) && <Button data-action="boards.cell.clear" size="xs" variant="ghost" className="mt-1.5" onClick={onClear}>Clear</Button>}</div>
function DateEditor({ value, onSet, close, withTime }: { value: { date: string; time?: string } | null; onSet: (v: unknown) => void; close: () => void; withTime: boolean }) {
  const { weekStart } = useBoard(), [timed, setTimed] = useState(withTime || !!value?.time), [time, setTime] = useState(value?.time ?? ''), now = today()
  const pick = (d: string) => { const t = timed ? parseTime(time) : null; onSet({ date: d, ...(t ? { time: t } : {}) }); if (!timed) close() }, saveTime = () => { const t = parseTime(time); setTime(t ?? ''); if (value?.date) onSet({ date: value.date, ...(t ? { time: t } : {}) }) }
  return <div className="grid gap-2"><div className="flex gap-2"><DateInput autoFocus label="Date" value={value?.date} onChange={(d) => (d ? pick(d) : (onSet(null), close()))} />{timed && <Input data-action="boards.cell.time" aria-label="Time" placeholder="09:00" value={time} onChange={(e) => setTime(e.target.value)} onBlur={saveTime} onKeyDown={(e) => { if (e.key === 'Enter') { saveTime(); close() } }} className="h-8 w-20 text-sm" />}</div>
    <Calendar weekStart={weekStart} value={value?.date ? { start: value.date, end: value.date } : null} onPick={pick} />
    <div className="flex flex-wrap items-center gap-1 border-t border-line pt-2">{([['Today', now], ['Tomorrow', addDays(now, 1)], ['Next week', addDays(startOfWeek(now, 1), 7)]] as const).map(([l, d]) => <Button data-action="boards.cell.pick" key={l} data-item={l} size="xs" variant="ghost" onClick={() => pick(d)}>{l}</Button>)}<span className="ml-auto flex items-center gap-1.5 text-xs text-ink-2">Time<Switch data-action="boards.cell.add-a-time" label="Add a time" checked={timed} onChange={(v) => { setTimed(v); if (!v && value?.time) onSet({ date: value.date }) }} /></span></div>
    {value && <Button data-action="boards.cell.date-editor.clear" size="xs" variant="ghost" onClick={() => { onSet(null); close() }}>Clear</Button>}</div>
}
function RangeEditor({ value, onSet, close }: { value: DateRange | null; onSet: (v: unknown) => void; close: () => void }) {
  const { weekStart } = useBoard(), [from, setFrom] = useState<string | null>(null), now = today(), m = `${now.slice(0, 7)}-01`
  const pick = (d: string) => { if (!from) setFrom(d); else { onSet(d < from ? { start: d, end: from } : { start: from, end: d }); setFrom(null); close() } }, cur = value?.start ? value : null
  return <div className="grid gap-2"><div className="flex w-61 items-center gap-1.5"><DateInput autoFocus label="Start" value={from ?? cur?.start} onChange={(d) => { if (!d) { onSet(null); close() } else if (cur) onSet({ start: d, end: d > cur.end ? d : cur.end }); else setFrom(d) }} />–<DateInput label="End" value={from ? null : cur?.end} onChange={(d) => { const s = from ?? cur?.start; if (d) { onSet(s && s <= d ? { start: s, end: d } : { start: d, end: s ?? d }); setFrom(null) } }} /></div>
    <Calendar weekStart={weekStart} value={from ? { start: from, end: from } : cur} preview={from} onPick={pick} /><p className="text-xs text-ink-3" aria-live="polite">{from ? 'Now choose the end date' : 'Choose a start date'}</p>
    <div className="flex flex-wrap gap-1 border-t border-line pt-2">{([['This week', startOfWeek(now, weekStart), addDays(startOfWeek(now, weekStart), 6)], ['Next week', addDays(startOfWeek(now, weekStart), 7), addDays(startOfWeek(now, weekStart), 13)], ['This month', m, addDays(addMonths(m, 1), -1)]] as const).map(([l, start, end]) => <Button data-action="boards.cell.start" key={l} data-item={l} size="xs" variant="ghost" onClick={() => { onSet({ start, end }); close() }}>{l}</Button>)}{cur && <Button data-action="boards.cell.range-editor.clear" size="xs" variant="ghost" className="ml-auto" onClick={() => { onSet(null); close() }}>Clear</Button>}</div></div>
}
function WeekEditor({ value, onSet }: { value: DateRange | null; onSet: (v: unknown) => void }) { const { weekStart } = useBoard(); return <div className="grid gap-1"><Calendar weekStart={weekStart} value={value?.start ? value : null} onPick={(d) => { const s = startOfWeek(d, weekStart); onSet({ start: s, end: addDays(s, 6) }) }} /><p className="flex items-center justify-between text-xs text-ink-3">{value?.start ? `Week ${isoWeek(value.start)}, from ${fmtDay(value.start, { day: 'numeric', month: 'short' })}` : 'Choose any day in the week'}{value && <Button data-action="boards.cell.week-editor.clear" size="xs" variant="ghost" onClick={() => onSet(null)}>Clear</Button>}</p></div> }
function LongEditor({ value, onSave, label }: { value: string; onSave: (v: string) => void; label: string }) { const [t, setT] = useState(value); return <div className="grid gap-2"><Textarea data-action="boards.cell.set-t" autoFocus aria-label={label} rows={7} value={t} onChange={(e) => setT(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) { e.preventDefault(); onSave(t) } }} /><div className="flex items-center justify-between"><span className="text-xs text-ink-3">⌘ Enter to save</span><Button data-action="boards.cell.save" variant="primary" onClick={() => onSave(t)}>Save</Button></div></div> }
function LinkEditor({ value, onSave }: { value: unknown; onSave: (v: unknown) => void }) {
  const l = asLink('link', value), [url, setUrl] = useState(l?.href ?? ''), [text, setText] = useState(l && l.text !== l.href ? l.text : ''), [bad, setBad] = useState(false)
  const save = () => { if (!url.trim()) { onSave(null); return } const h = asLink('link', url)?.href; if (!h) { setBad(true); return } onSave(text.trim() ? { url: h, text: text.trim() } : h) }
  return <form className="grid gap-2" onSubmit={(e) => { e.preventDefault(); save() }}><Input data-action="boards.cell.address" autoFocus aria-label="Address" aria-invalid={bad} placeholder="example.com/page" value={url} onChange={(e) => { setUrl(e.target.value); setBad(false) }} />{bad && <p role="alert" className="text-xs text-danger">That isn&apos;t a web address.</p>}<Input data-action="boards.cell.text-to-show" aria-label="Text to show" placeholder="Text to show (optional)" value={text} onChange={(e) => setText(e.target.value)} /><div className="flex justify-end gap-2">{!!value && <Button data-action="boards.cell.link-editor.clear" onClick={() => onSave(null)}>Clear</Button>}<Button data-action="boards.cell.link-editor.save" type="submit" variant="primary">Save</Button></div></form>
}
function TimeSummary({ value, hoursPerDay, item }: { value: unknown; hoursPerDay: number; item: Item }) { const { openItem } = useBoard(), min = typeof value === 'object' && value ? Number((value as { minutes?: number }).minutes ?? 0) : Number(value ?? 0); return <div className="grid gap-2"><p className="text-sm"><span className="font-mono text-lg font-semibold">{hm(min)}</span> <span className="text-ink-2">logged, about {(min / 60 / hoursPerDay).toFixed(1)} working days</span></p><Button data-action="boards.cell.see-time-entries" onClick={() => openItem(item.id)}>See time entries</Button></div> }
