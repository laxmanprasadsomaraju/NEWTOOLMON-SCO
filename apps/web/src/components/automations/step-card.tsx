'use client'
import { ArrowDown, ArrowUp, Trash2 } from 'lucide-react'
import type { Spec, Step } from '@/lib/automation'
import { stepBoard } from '@/lib/automation'
import { useBoardDef } from '@/lib/fields'
import { Icon } from '@/components/icon'
import { Dialog, IconButton, SearchInput } from '@/components/ui'
import { useState } from 'react'
import { GROUP_ICONS } from './data'
import { StepField } from './step-field'
export function StepCard({ word, steps, at, spec, home, onChange, onSwap, onRemove, onMove, writing, tokens, canCreated, errors }: { word: string; steps: Step[]; at: number; spec?: Spec; home: string | null; onChange: (s: Step) => void; onSwap: () => void; onRemove?: () => void; onMove?: (d: -1 | 1) => void; writing: boolean; tokens: string[]; canCreated: boolean; errors: Record<string, string> }) {
  const step = steps[at]!, def = useBoardDef(stepBoard(steps, at, home)).data
  // Choosing another column, board or record type makes the settings that depend on it meaningless.
  const set = (name: string, v: unknown) => { const n: Step = { ...step, [name]: v }; if (name === 'column') { delete n.from; delete n.to; delete n.value } if (name === 'board_id') { delete n.group_id; delete n.cells } if (name === 'resource') { delete n.field; delete n.to; delete n.values } if (name === 'field') delete n.to; if (name === 'target') { delete n.column; delete n.value; delete n.group_id } onChange(n) }
  return <section className="card p-3"><header className="flex items-center gap-2"><span className="w-12 shrink-0 text-sm font-semibold text-accent-ink">{word}</span><button onClick={onSwap} className="flex min-w-0 flex-1 items-center gap-2 rounded-md px-1.5 py-1 text-left hover:bg-hover"><Icon name={GROUP_ICONS[spec?.group ?? ''] ?? 'zap'} className="size-4 shrink-0 text-ink-3" /><span className="truncate font-medium">{spec?.label ?? 'Choose'}</span><span className="text-xs text-ink-3">Change</span></button>{onMove && <><IconButton label="Move up" icon={ArrowUp} disabled={at === 0} onClick={() => onMove(-1)} /><IconButton label="Move down" icon={ArrowDown} disabled={at === steps.length - 1} onClick={() => onMove(1)} /></>}{onRemove && <IconButton label="Remove step" icon={Trash2} onClick={onRemove} />}</header>
    {errors[''] && <p role="alert" className="mt-1 text-sm text-danger sm:ml-14">{errors['']}</p>}{!!spec?.fields.length && <div className="mt-3 grid gap-3 sm:ml-14 sm:grid-cols-2">{spec.fields.map((f) => <StepField key={`${step.type}.${f.name}`} spec={f} step={step} set={(v) => set(f.name, v)} def={def} writing={writing} tokens={tokens} canCreated={canCreated} error={errors[f.name]} />)}</div>}</section>
}
export function SpecPicker({ open, onClose, title, specs, onPick }: { open: boolean; onClose: () => void; title: string; specs: Spec[]; onPick: (s: Spec) => void }) {
  const [q, setQ] = useState(''), hit = specs.filter((s) => `${s.label} ${s.description ?? ''} ${s.group}`.toLowerCase().includes(q.toLowerCase())), groups = [...new Set(hit.map((s) => s.group))]
  return <Dialog open={open} onOpenChange={(v) => { if (!v) { setQ(''); onClose() } }} title={title} size="lg"><SearchInput value={q} onChange={setQ} placeholder="Search" className="mb-4 w-full" /><div className="grid gap-4">{groups.map((g) => <section key={g}><h3 className="mb-1.5 flex items-center gap-1.5 text-sm text-ink-2"><Icon name={GROUP_ICONS[g] ?? 'zap'} className="size-4" />{g}</h3><div className="grid gap-1 sm:grid-cols-2">{hit.filter((s) => s.group === g).map((s) => <button key={s.type} onClick={() => { setQ(''); onPick(s) }} className="rounded-md px-2.5 py-2 text-left hover:bg-hover"><span className="block text-sm font-medium">{s.label}</span><span className="text-xs text-ink-2">{s.description}</span></button>)}</div></section>)}{!hit.length && <p className="text-sm text-ink-3">Nothing matches “{q}”.</p>}</div></Dialog>
}
