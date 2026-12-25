'use client'
import { Check, RotateCcw } from 'lucide-react'
import { useState } from 'react'
import { cn } from '@/lib/format'
import { faint, inkOn, isHex, PALETTES, visible } from '@/lib/look'
import { useDark, useSeries } from '@/components/charts'
import { Popover } from '@/components/ui'

/** Colours of the current palette, all others, and any of your own. Says so when one is hard to see. */
export function ColorPick({ value, onPick, auto = 'Automatic' }: { value?: string; onPick: (c: string | undefined) => void; auto?: string | null }) {
  const dark = useDark(), own = useSeries(), [text, setText] = useState(value ?? ''), warn = value ? faint(value) : null, m = dark ? 1 : 0
  const all = [...new Set([...own, ...PALETTES.vivid.colors[m], ...PALETTES.earth.colors[m], ...PALETTES.strong.colors[m]])].slice(0, 23)
  const put = (c: string) => { const h = (c.startsWith('#') ? c : `#${c}`).toLowerCase(); setText(c); if (isHex(h)) onPick(h) }
  return <div className="grid w-56 gap-2">{auto && <button type="button" data-action="charts.color.auto" aria-pressed={!value} onClick={() => { setText(''); onPick(undefined) }} className="flex h-7 items-center gap-2 rounded-md px-1.5 text-sm hover:bg-hover"><RotateCcw className="size-3.5 text-ink-3" />{auto}{!value && <Check className="ml-auto size-3.5" />}</button>}
    <div role="group" aria-label="Colours" className="grid grid-cols-8 gap-1">{[...all, '#8b8d98'].map((c) => <button type="button" key={c} data-action="charts.color.pick" data-item={c} aria-label={c} aria-pressed={value === c} onClick={() => { setText(c); onPick(c) }} className="grid size-6 place-items-center rounded-md focus-visible:outline-2 focus-visible:outline-offset-2" style={{ background: c }}>{value === c && <Check className="size-3.5" strokeWidth={3} style={{ color: inkOn(c) }} />}</button>)}</div>
    <div className="flex items-center gap-1.5"><label className="relative size-7.5 shrink-0 cursor-pointer overflow-hidden rounded-md border border-line-strong" style={{ background: value ?? 'var(--sunken)' }}><input data-action="charts.color.any" type="color" aria-label="Any colour" value={value && isHex(value) ? value : '#2f7de1'} onChange={(e) => put(e.target.value)} className="absolute inset-0 cursor-pointer opacity-0" /></label><input data-action="charts.color.code" aria-label="Colour code" placeholder="#2f7de1" value={text} onChange={(e) => put(e.target.value.trim())} className="field h-7.5 text-sm" /></div>
    {warn && <p role="status" className="flex items-center gap-1.5 text-xs text-ink-2"><span className="size-3 rounded-sm" style={{ background: visible(value!, dark) }} />{warn}. It is made a little {dark ? 'lighter' : 'darker'} there.</p>}</div>
}
/** A square that opens the picker. */
export function ColorButton({ value, shown, onPick, label, auto, className }: { value?: string; /** What is used now, when nothing was picked. */ shown?: string; onPick: (c: string | undefined) => void; label: string; auto?: string | null; className?: string }) {
  return <Popover className="w-auto p-2" trigger={<button type="button" data-action="charts.color.open" data-item={label} aria-label={`Colour of ${label}`} title={value ? `Picked: ${value}` : 'Automatic'} className={cn('size-6 shrink-0 rounded-md border border-line-strong', className)} style={{ background: value ?? shown ?? 'repeating-linear-gradient(135deg, var(--sunken) 0 4px, var(--surface) 4px 8px)' }} />}><ColorPick value={value} onPick={onPick} auto={auto} /></Popover>
}
