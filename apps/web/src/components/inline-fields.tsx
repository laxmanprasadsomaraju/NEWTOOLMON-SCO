'use client'
import { useEffect, useRef, useState } from 'react'
import type { Filter, Row } from '@/lib/api'
import { useResource, useSave, type Field } from '@/lib/data'
import { cn, HUES, human } from '@/lib/format'
import { Button, FormField, Input, Popover } from '@/components/ui'
import { FieldInput, RefPicker, Value } from '@/components/records'

const TYPED = new Set(['text', 'long', 'int', 'num', 'money', 'pct', 'datetime', 'date', 'tags'])
function One({ field, row, resource, label, disabled, filter }: { filter?: Filter; field: Field; row: Row; resource: string; label?: string; disabled: boolean }) {
  const save = useSave(resource); const server = row[field.name]; const [v, setV] = useState<unknown>(server); const latest = useRef<unknown>(server)
  const set = (x: unknown) => { latest.current = x; setV(x) }
  useEffect(() => set(server), [JSON.stringify(server)]) // eslint-disable-line react-hooks/exhaustive-deps
  const commit = () => { const x = latest.current, n = x === '' ? null : x; if (JSON.stringify(n ?? null) === JSON.stringify(server ?? null)) return; if (field.required && n === null) return set(server); save.mutate({ id: row.id, [field.name]: n }, { onError: () => set(server) }) }
  const text = label ?? human(field.name)
  if (disabled || field.readonly) return <div className="grid min-w-0 content-start gap-1"><span className="text-sm font-medium text-ink-2">{text}</span><div className="min-h-8.5 min-w-0 truncate py-1.5 text-sm">{server === null || server === undefined || server === '' ? <span className="text-ink-3">–</span> : <Value field={field} row={row} />}</div></div>
  // The tag input adds its pending tag on its own blur, so commit after that has run.
  return <div data-field={field.name} className={cn('min-w-0', (field.type === 'long' || field.type === 'tags') && 'sm:col-span-full')} onBlur={(e) => { if (TYPED.has(field.type) && !e.currentTarget.contains(e.relatedTarget)) setTimeout(commit) }} onKeyDown={(e) => { if (e.key === 'Enter' && e.target instanceof HTMLInputElement && field.type !== 'tags') e.target.blur() }}><FormField label={text} required={field.required}>{(p) => filter && field.type === 'ref' ? <RefPicker data-action="inline-fields.ref-picker" {...p} resource={field.of as string} filter={filter} value={(v as string) || null} label={v === server ? row._labels?.[field.name] : undefined} onChange={(x) => { set(x); commit() }} /> : <FieldInput {...p} field={field} value={v} label={v === server ? row._labels?.[field.name] : undefined} onChange={(x) => { set(x); if (!TYPED.has(field.type)) commit() }} />}</FormField></div>
}
/** A record's fields, each saved on its own as you leave it. Names may be `field` or [field, label]. */
export function InlineFields({ resource, row, fields, className, readOnly, filters }: { resource: string; /** true for all, or the names that are fixed */ readOnly?: boolean | string[]; /** narrows what a reference may pick */ filters?: Record<string, Filter | undefined>; row: Row; fields: (string | [string, string])[]; className?: string }) {
  const res = useResource(resource); if (!res) return null
  return <div className={cn('grid gap-x-4 gap-y-3 sm:grid-cols-2', className)}>{fields.map((x) => { const [n, l] = Array.isArray(x) ? x : [x, undefined]; const f = res.fields.find((y) => y.name === n); return f && <One key={`${row.id}${n}`} field={f} row={row} resource={resource} label={l} filter={filters?.[n]} disabled={!res.can_write || (Array.isArray(readOnly) ? readOnly.includes(n) : !!readOnly)} /> })}</div>
}
/** Text input that saves when you leave it and restores the old value if you empty it. */
export function SaveInput({ value, onSave, ...p }: { value: string | number; onSave: (v: string) => void } & Omit<React.ComponentProps<typeof Input>, 'value' | 'defaultValue'>) { return <Input data-action="inline-fields.value" key={String(value)} data-item={String(value)} defaultValue={value} onBlur={(e) => { const v = e.target.value.trim(); if (!v) e.target.value = String(value); else if (v !== String(value)) onSave(v) }} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} {...p} /> }
export function ColorPicker({ value, onChange, label }: { value?: string | null; onChange: (c: string) => void; label: string }) {
  const [open, setOpen] = useState(false)
  return <Popover open={open} onOpenChange={setOpen} className="w-auto" trigger={<Button data-action="inline-fields.press" variant="ghost" size="icon" aria-label={label}><span className="size-4 rounded-full border border-line-strong" style={{ background: value ?? 'var(--sunken)' }} /></Button>}><div role="radiogroup" aria-label={label} className="grid grid-cols-6 gap-1.5">{HUES.map((h) => <button data-action="inline-fields.color-picker.press" key={h} data-item={h} type="button" role="radio" aria-checked={h === value} aria-label={h} onClick={() => { onChange(h); setOpen(false) }} className={cn('size-6 rounded-full', h === value && 'outline-2 outline-offset-2 outline-accent')} style={{ background: h }} />)}</div></Popover>
}
