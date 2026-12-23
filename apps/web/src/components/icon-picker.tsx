'use client'
import { iconNames } from 'lucide-react/dynamic'
import { useDeferredValue, useState, type ReactNode } from 'react'
import { HUES } from '@/lib/format'
import { Icon } from '@/components/icon'
import { Button, Input, Popover } from '@/components/ui'
const COMMON = ['file-text', 'book-open', 'notebook-pen', 'clipboard-list', 'lightbulb', 'rocket', 'target', 'flag', 'star', 'heart', 'users', 'user', 'building-2', 'briefcase', 'handshake', 'calendar', 'clock', 'bell', 'map', 'compass', 'layers', 'boxes', 'package', 'truck', 'wrench', 'hammer', 'bug', 'code', 'database', 'server', 'shield', 'lock', 'key', 'wallet', 'receipt', 'banknote', 'chart-line', 'megaphone', 'mail', 'phone', 'camera', 'palette', 'music', 'leaf', 'sun', 'coffee', 'graduation-cap', 'scale']
export function IconPicker({ value, onChange, trigger, clearable }: { value?: string | null; onChange: (v: string | null) => void; trigger: ReactNode; clearable?: boolean }) {
  const [q, setQ] = useState(''), dq = useDeferredValue(q.trim().toLowerCase()), [open, setOpen] = useState(false); const found = dq ? iconNames.filter((n) => n.includes(dq.replace(/\s+/g, '-'))).slice(0, 64) : COMMON
  const pick = (v: string | null) => { onChange(v); setOpen(false) }
  return <Popover open={open} onOpenChange={setOpen} trigger={trigger}><Input autoFocus aria-label="Search icons" placeholder="Search icons" value={q} onChange={(e) => setQ(e.target.value)} className="mb-2 h-8" /><div className="grid max-h-56 grid-cols-8 gap-0.5 overflow-y-auto">{found.map((n) => <button type="button" key={n} aria-label={n.replace(/-/g, ' ')} title={n.replace(/-/g, ' ')} aria-pressed={n === value} onClick={() => pick(n)} className="grid size-8 place-items-center rounded-md hover:bg-hover aria-pressed:bg-accent-soft aria-pressed:text-accent-ink"><Icon name={n} /></button>)}</div>{!found.length && <p className="py-4 text-center text-sm text-ink-3">No icon has that name</p>}{clearable && value && <Button variant="ghost" className="mt-1 w-full" onClick={() => pick(null)}>Remove icon</Button>}</Popover>
}
export function ColorPicker({ value, onChange, label = 'Colour' }: { value?: string | null; onChange: (v: string) => void; label?: string }) {
  return <div role="radiogroup" aria-label={label} className="flex flex-wrap items-center gap-1.5 py-1">{HUES.map((h) => <button type="button" key={h} role="radio" aria-checked={value?.toLowerCase() === h} aria-label={h} onClick={() => onChange(h)} className="size-6 rounded-full aria-checked:ring-2 aria-checked:ring-ink aria-checked:ring-offset-2 aria-checked:ring-offset-surface" style={{ background: h }} />)}<input type="color" aria-label="Custom colour" value={/^#[0-9a-f]{6}$/i.test(value ?? '') ? value! : HUES[0]} onChange={(e) => onChange(e.target.value)} className="size-6 cursor-pointer rounded bg-transparent" /></div>
}
