'use client'
/** Coloured options, edited in place: create, rename, recolour, reorder. Used by board labels, own fields and project statuses. */
import { closestCenter, DndContext, KeyboardSensor, PointerSensor, useSensor, useSensors, type DragEndEvent } from '@dnd-kit/core'
import { arrayMove, SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from '@dnd-kit/sortable'
import { CSS } from '@dnd-kit/utilities'
import { CircleCheckBig, GripVertical, Plus, X } from 'lucide-react'
import { newOptionId } from '@/lib/boards/cells'
import type { Option } from '@/lib/boards/types'
import { cn, HUES } from '@/lib/format'
import { Button, Input, Popover, Tip } from '@/components/ui'

export function Swatches({ value, onPick, label = 'Colour' }: { value?: string; onPick: (c: string) => void; label?: string }) {
  return <div role="radiogroup" aria-label={label} className="grid grid-cols-6 gap-1.5">{HUES.map((h) => <button data-action="boards.option-editor.pick" type="button" key={h} data-item={h} role="radio" aria-checked={h === value} aria-label={h} onClick={() => onPick(h)} className={cn('size-7 rounded-md', h === value && 'ring-2 ring-ink ring-offset-2 ring-offset-raised')} style={{ background: h }} />)}<label className="relative col-span-6 mt-1 flex h-7 cursor-pointer items-center gap-2 rounded-md border border-line px-2 text-xs text-ink-2"><span className="size-4 rounded" style={{ background: value }} />Custom colour<input data-action="boards.option-editor.custom-colour" type="color" value={value ?? '#0f6b56'} onChange={(e) => onPick(e.target.value)} className="absolute inset-0 cursor-pointer opacity-0" aria-label="Custom colour" /></label></div>
}
function Line({ o, status, onChange, onRemove }: { o: Option; status: boolean; onChange: (p: Partial<Option>) => void; onRemove: () => void }) {
  const s = useSortable({ id: o.id })
  return <li data-item={o.id} ref={s.setNodeRef} style={{ transform: CSS.Translate.toString(s.transform), transition: s.transition }} className={cn('flex items-center gap-1', s.isDragging && 'relative z-10 opacity-80')}>
    <button data-action="boards.option-editor.move" type="button" aria-label={`Move ${o.label}`} {...s.attributes} {...s.listeners} className="cursor-grab touch-none text-ink-3 hover:text-ink"><GripVertical className="size-4" /></button><Popover className="w-auto" trigger={<button data-action="boards.option-editor.colour-of" type="button" aria-label={`Colour of ${o.label}`} className="size-6 shrink-0 rounded-md" style={{ background: o.color }} />}><Swatches value={o.color} onPick={(color) => onChange({ color })} /></Popover>
    <Input data-action="boards.option-editor.label" aria-label="Label" value={o.label} onChange={(e) => onChange({ label: e.target.value })} className="h-7.5 px-2" />{status && <Tip label={o.done ? 'Counts as done' : 'Mark as done state'}><button data-action="boards.option-editor.counts-as-done" type="button" aria-label="Counts as done" aria-pressed={!!o.done} onClick={() => onChange({ done: !o.done })} className={cn('grid size-7 shrink-0 place-items-center rounded-md hover:bg-hover', o.done ? 'text-ok' : 'text-ink-3')}><CircleCheckBig className="size-4" /></button></Tip>}<button data-action="boards.option-editor.remove" type="button" aria-label={`Remove ${o.label}`} onClick={onRemove} className="grid size-7 shrink-0 place-items-center rounded-md text-ink-3 hover:bg-hover hover:text-danger"><X className="size-4" /></button></li>
}
/** Edits a list of options in place; the caller decides when to save. */
export function OptionsForm({ value, onChange, status }: { value: Option[]; onChange: (o: Option[]) => void; status: boolean }) {
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 4 } }), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }))
  const end = (e: DragEndEvent) => { const a = value.findIndex((o) => o.id === e.active.id), b = value.findIndex((o) => o.id === e.over?.id); if (a >= 0 && b >= 0 && a !== b) onChange(arrayMove(value, a, b)) }
  return <div><DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={end}><SortableContext items={value.map((o) => o.id)} strategy={verticalListSortingStrategy}><ul className="grid gap-1.5">{value.map((o) => <Line key={o.id} o={o} status={status} onChange={(p) => onChange(value.map((x) => (x.id === o.id ? { ...x, ...p } : x)))} onRemove={() => onChange(value.filter((x) => x.id !== o.id))} />)}</ul></SortableContext></DndContext>
    <Button data-action="boards.option-editor.add-label" variant="ghost" icon={Plus} className="mt-1.5" onClick={() => onChange([...value, { id: newOptionId(), label: `Label ${value.length + 1}`, color: HUES[value.length % HUES.length]! }])}>Add label</Button></div>
}
export const tidyOptions = (l: Option[]) => l.filter((o) => o.label.trim()).map((o, i) => ({ ...o, label: o.label.trim(), position: i }))
