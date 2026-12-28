'use client'
import { useEffect, useState } from 'react'
import { parseNum } from '@/lib/billing'
import { num } from '@/lib/format'

/** An amount changed where it stands. Empty means nothing of their own, and shows in grey what counts instead. */
export function MoneyCell({ value, shown, label, 'data-action': act, 'data-item': item, disabled, onSave }: { value: number | null; shown?: number; label: string; 'data-action': string; 'data-item': string; disabled?: boolean; onSave: (v: number | null) => void }) {
  const text = value === null ? '' : String(value), [t, setT] = useState(text); useEffect(() => setT(text), [text]); const n = parseNum(t), bad = !!t.trim() && (n === null || n < 0)
  return <input data-action={act} data-item={item} aria-label={label} aria-invalid={bad || undefined} disabled={disabled} inputMode="decimal" autoComplete="off" className="cell w-full min-w-20 text-right" value={t} placeholder={shown ? num(shown) : '–'} onFocus={(e) => e.target.select()} onChange={(e) => setT(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); if (e.key === 'Escape') setT(text) }} onBlur={() => { if (bad) return setT(text); const v = t.trim() ? n : null; if (v !== value) onSave(v) }} />
}
