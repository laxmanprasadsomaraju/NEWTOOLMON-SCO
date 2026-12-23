'use client'
import { useEffect, useRef, useState } from 'react'
import { parseNum } from '@/lib/billing'
import { cn } from '@/lib/format'
const show = (v: number, min: number) => new Intl.NumberFormat(undefined, { minimumFractionDigits: min, maximumFractionDigits: 4, useGrouping: false }).format(v)
/** Numeric grid cell: totals follow every keystroke, the text is tidied when you leave. */
export function NumCell({ value, onChange, label, min = 0, max, cell, disabled, className, blankZero }: { value: number; onChange: (v: number) => void; label: string; min?: number; max?: number; cell?: Record<string, unknown>; disabled?: boolean; className?: string; blankZero?: boolean }) {
  const text = blankZero && !value ? '' : show(value, min); const [t, setT] = useState(text); const [bad, setBad] = useState(false); const focused = useRef(false)
  useEffect(() => { if (!focused.current) setT(text) }, [text])
  return <input data-action="finance.num-cell.bad" {...cell} aria-label={label} aria-invalid={bad || undefined} inputMode="decimal" autoComplete="off" disabled={disabled} value={t} className={cn('cell text-right', className)} onFocus={(e) => { focused.current = true; e.target.select() }} onChange={(e) => { setT(e.target.value); const n = parseNum(e.target.value), ok = n !== null && (max === undefined || (n >= 0 && n <= max)); setBad(!ok); if (ok) onChange(n) }} onBlur={() => { focused.current = false; setBad(false); setT(text) }} />
}
