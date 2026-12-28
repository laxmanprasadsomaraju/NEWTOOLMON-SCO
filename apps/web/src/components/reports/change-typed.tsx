'use client'
/** Values typed straight into the cell: text, numbers, times and days. */
import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import type { Spec } from '@/lib/change'
import { date, hm, parseDuration } from '@/lib/format'
import { Input } from '@/components/ui'

export type Move = 'down' | 'right' | 'left' | undefined
export type EditorProps = { spec: Spec; value: unknown; label?: string; initial?: string; name: string; /** Undefined: nothing was changed. */ onDone: (value: unknown, text?: string, move?: Move) => void; onCancel: () => void }
/** Typed straight into the cell; everything else opens beside it. */
export const TYPED: Spec['kind'][] = ['text', 'number', 'minutes', 'date', 'datetime']
const local = (s: string) => { const d = new Date(s); return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16) }
export function Typed({ spec, value, initial, name, onDone, onCancel, className }: EditorProps & { className?: string }) {
  const k = spec.kind, was = value === null || value === undefined ? '' : k === 'minutes' ? hm(value) : k === 'datetime' ? local(String(value)) : String(value), [v, setV] = useState(k === 'date' || k === 'datetime' ? was : initial ?? was), [bad, setBad] = useState(false), over = useRef(false), el = useRef<HTMLInputElement>(null)
  useEffect(() => { const e = el.current; if (!e) return; e.focus({ preventScroll: true }); if (initial === undefined && e.type !== 'date' && e.type !== 'datetime-local') e.select() }, [initial])
  const done = (move?: Move) => {
    if (over.current) return; const t = v.trim(); if (t === was.trim()) { over.current = true; onDone(undefined, undefined, move); return }
    let x: unknown = t || null; if (t) { if (k === 'number') x = Number(t); else if (k === 'minutes') x = parseDuration(t); else if (k === 'datetime') x = new Date(t).toISOString() }
    if ((t && x === null) || Number.isNaN(x)) { setBad(true); return } over.current = true; onDone(x, k === 'date' ? date(t) : k === 'datetime' ? date(t, 'd MMM yyyy, HH:mm') : t, move)
  }
  const keys = (e: KeyboardEvent) => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); over.current = true; onCancel() } else if (e.key === 'Enter') { e.preventDefault(); done('down') } else if (e.key === 'Tab') { e.preventDefault(); done(e.shiftKey ? 'left' : 'right') } }
  return <Input ref={el} data-action="reports.change.value" data-item={name} aria-label={name} aria-invalid={bad} title={bad ? (k === 'minutes' ? 'Write a time such as 1:30' : 'This can’t be read') : undefined} type={k === 'number' ? 'number' : k === 'date' ? 'date' : k === 'datetime' ? 'datetime-local' : 'text'} step={spec.whole ? 1 : 'any'} value={v} onChange={(e) => { setV(e.target.value); setBad(false) }} onKeyDown={keys} onBlur={() => done()} className={className} />
}
